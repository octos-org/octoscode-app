//! #D2a / A3 — board 2, sidebar half (screens 1-5): the ONE owner of the
//! product sidebar's action ids AND the projection the native sidebar draws.
//!
//! Screens (design/stage-a/phase4-new2/atlas.png, operator-approved board 2):
//! 1 grouped tree, 2 per-session statuses, 3 search, 4 a collapsed workspace
//! with its overflow menu, 5 the compact (phone) drawer.
//!
//! The web reference is `features/shell/ProductSidebar.tsx` (+ its CSS): the
//! tree groups sessions by workspace (`workspace-session-catalog.ts`), each
//! row carries a status slot (`StatusDot`, `ProductSidebar.tsx:1316-1347`)
//! and a relative time (`relative-time.ts`), search is fail-closed, and below
//! 760 px the sidebar becomes a drawer (`use-compact-layout.ts`,
//! `NavigationSurface.tsx`).
//!
//! ## Action ids (ONE owner: `lib.rs::perform_action` routes these here first)
//!
//! The 13 ids the five Stage B cards declare (`phase4n2-01..05`
//! `service-actions.json`) plus the three the native chrome adds
//! (`drawer.open`, `sidebar.sort`, `workspace.rename.cancel`):
//!
//!   new_chat, session.open,
//!   workspace.toggle, workspace.add, workspace.rename, workspace.remove,
//!   workspace.menu, workspace.new_chat_here,
//!   sidebar.mode.grouped, sidebar.mode.flat, sidebar.sort,
//!   search.focus, search.clear, drawer.open, drawer.close,
//!   workspace.rename.cancel, sidebar.collapse, sidebar.expand, search.open,
//!   session.delete, session.delete.cancel, session.delete.confirm,
//!   session.menu, session.rename, session.rename.cancel
//!
//! Workspace-scoped ids address a GROUP by its index in the last projection
//! ([`project`] records the order), the same item-index contract the native
//! chrome uses for `thread.open`. `session.open` carries the session's index
//! in the STORE's list, so it routes through the router's own `thread.open`.
//!
//! Everything here is UI-local except `session.open` / `new_chat` /
//! `workspace.new_chat_here`, which the caller performs through the
//! conversation router (the production path the web's session list uses),
//! and `session.delete.confirm`, which the caller performs through Session
//! history's own `session/delete` (`board3::switcher::delete_session`). A
//! chat rename is committed from its field ([`rename_chat_commit`]) and sent
//! by the caller through `session/title.set` ([`rename_session`]).

use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, OnceLock};

use serde_json::{json, Value};

use octoscode_store::Store;

use crate::bindings::Ctx;
use crate::i18n::{tr, tr1, tr_with};

/// The action ids the sidebar owns. ONE OWNER: these never reach the
/// conversation router — `lib.rs` routes them through [`resolve`] first.
pub const ACTIONS: &[(&str, &str)] = &[
    ("new_chat", "mint a fresh session and open it (the sidebar's New chat row)"),
    ("session.open", "open the session the clicked row names (its store index)"),
    ("workspace.toggle", "expand/collapse a workspace group's session rows"),
    ("workspace.add", "add a workspace (opens the folder browser)"),
    ("workspace.rename", "start renaming a workspace (the overflow menu)"),
    ("workspace.remove", "remove a workspace from the sidebar"),
    ("workspace.menu", "open/close a workspace row's overflow menu"),
    ("workspace.new_chat_here", "new session in the clicked workspace"),
    ("sidebar.mode.grouped", "the grouped (by workspace) view mode"),
    ("sidebar.mode.flat", "the flat (All) view mode"),
    ("search.focus", "focus the sidebar's Search chats field"),
    ("search.clear", "clear the search query and restore every row"),
    ("drawer.close", "close the compact/mobile navigation drawer"),
    // Native chrome additions (no Stage B card declares these):
    ("drawer.open", "open the compact/mobile navigation drawer"),
    ("sidebar.sort", "cycle the session order (Recent / Oldest)"),
    ("workspace.rename.cancel", "abandon an in-progress workspace rename"),
    // The web's collapsed rail (`.collapsed`, 56 px; ProductSidebar.tsx:532
    // "Collapse sidebar" / "Expand sidebar").
    ("sidebar.collapse", "collapse the sidebar to its 56 px icon rail"),
    ("sidebar.expand", "expand the sidebar from its rail"),
    ("search.open", "expand the sidebar and focus Search chats (the rail's search)"),
    // #18 — a chat row's delete, asked in place first (Session history's
    // A8 rules: only when `session/delete` is advertised, never the open chat).
    ("session.delete", "ask to delete the chat the row names (its store index)"),
    ("session.delete.cancel", "keep the chat (dismiss the row's confirmation)"),
    ("session.delete.confirm", "delete the chat the row's confirmation names"),
    // A chat row's context menu (a right-click or a long press): Rename
    // (only when `session/title.set` is advertised) and the row's Delete.
    ("session.menu", "open/close a chat row's context menu (its store index)"),
    ("session.rename", "start renaming the chat the row names (its store index)"),
    ("session.rename.cancel", "abandon an in-progress chat rename"),
];

/// Whether `id` is one of this screen's action ids.
pub fn is_action(id: &str) -> bool {
    ACTIONS.iter().any(|(a, _)| *a == id)
}

// ---------------------------------------------------------------- screen state

/// How the sidebar groups its rows (the board's "By workspace | All").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Sessions nested under their workspace.
    Grouped,
    /// One flat list.
    Flat,
}

impl Mode {
    pub fn id(self) -> &'static str {
        match self {
            Mode::Grouped => "grouped",
            Mode::Flat => "flat",
        }
    }
}

/// The session order (the board's "Recent ▾"; the web's three order modes,
/// `ProductSidebarOrderMode`, ProductSidebar.tsx:39 and :1125-1142).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    /// Newest first (the web's `updated`).
    Recent,
    /// Oldest first (the web's `oldest`, "Least recently opened").
    Oldest,
    /// The server's own order (the web's `manual`, "Fixed order").
    Fixed,
}

/// A desktop's sort control is a pop-up: it is open.
static SORT_MENU: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// See [`SORT_MENU`].
pub fn sort_menu_open() -> bool {
    SORT_MENU.load(std::sync::atomic::Ordering::Relaxed)
}

/// Choose an order from the pop-up.
pub fn choose_sort(sort: Sort) {
    sidebar().lock().unwrap().sort = sort;
    SORT_MENU.store(false, std::sync::atomic::Ordering::Relaxed);
}

impl Sort {
    pub fn label(self) -> &'static str {
        match self {
            Sort::Recent => "Recent",
            Sort::Oldest => "Oldest",
            Sort::Fixed => "Fixed",
        }
    }
}

/// Sidebar-local UI state (values the protocol never carries).
#[derive(Debug, Clone)]
pub struct SidebarUi {
    pub mode: Mode,
    pub sort: Sort,
    /// The search query (the field's live text).
    pub query: String,
    /// Whether the search field holds focus (`search.focus`).
    pub search_focused: bool,
    /// The compact/mobile drawer's open flag.
    pub drawer_open: bool,
    /// Collapsed workspace groups, by workspace key.
    pub collapsed: BTreeSet<String>,
    /// Which workspace's overflow menu is open (its key).
    pub menu_for: Option<String>,
    /// Which workspace is being renamed (its key).
    pub renaming: Option<String>,
    /// Display-name overrides set by Rename, by workspace key.
    pub names: HashMap<String, String>,
    /// Workspaces removed from the sidebar, by key.
    pub hidden: BTreeSet<String>,
    /// The group keys in the order the LAST projection drew them — the
    /// index contract every workspace-scoped action resolves through.
    pub last_groups: Vec<GroupKey>,
    /// A folder-browser request raised by `workspace.add` (the host consumes
    /// it with [`take_add_request`]).
    pub add_requested: bool,
    /// The sidebar is collapsed to its icon rail (desktop only).
    pub rail: bool,
    /// The expanded desktop column width, retained while collapsed.
    pub width: f64,
    /// The search field should take key focus (the host consumes it).
    pub focus_search: bool,
    /// #18 — the chat whose delete waits for its confirmation (its id).
    pub confirm_delete: Option<String>,
    /// #18 — the one chat delete in flight (single-flight, as the switcher).
    pub deleting: Option<String>,
    /// The chat whose context menu is open (its id).
    pub chat_menu: Option<String>,
    /// The chat whose title is a field in its row (its id).
    pub renaming_chat: Option<String>,
    /// That field's live text (the row's field follows it when redrawn).
    pub chat_title: String,
    /// The field should take key focus (the row consumes it when drawn).
    pub focus_chat_title: bool,
    /// The list item whose field holds the keys (a row redrawn into
    /// another item hands them over; only this field's actions count).
    pub chat_title_item: Option<usize>,
}

/// A projected group's identity: its key and the path a new session there
/// opens with (`None` when the workspace path is unknown).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupKey {
    pub key: String,
    pub label: String,
    pub path: Option<String>,
}

impl Default for SidebarUi {
    fn default() -> Self {
        Self {
            mode: Mode::Grouped,
            sort: Sort::Recent,
            query: String::new(),
            search_focused: false,
            drawer_open: false,
            collapsed: BTreeSet::new(),
            menu_for: None,
            renaming: None,
            names: HashMap::new(),
            hidden: BTreeSet::new(),
            last_groups: Vec::new(),
            add_requested: false,
            rail: false,
            width: crate::desk::by(280.0, 220.0),
            focus_search: false,
            confirm_delete: None,
            deleting: None,
            chat_menu: None,
            renaming_chat: None,
            chat_title: String::new(),
            focus_chat_title: false,
            chat_title_item: None,
        }
    }
}

static SIDEBAR: OnceLock<Mutex<SidebarUi>> = OnceLock::new();

fn sidebar() -> &'static Mutex<SidebarUi> {
    SIDEBAR.get_or_init(|| Mutex::new(SidebarUi::default()))
}

/// Test seam: reset the screen-local state between tests.
pub fn reset_state() {
    *sidebar().lock().unwrap() = SidebarUi::default();
}

/// A copy of the whole UI state (the chrome reads it once per frame).
pub fn snapshot() -> SidebarUi {
    sidebar().lock().unwrap().clone()
}

/// Keep the sidebar usable and leave at least 420 px for the conversation.
pub fn bounded_width(width: f64, window_width: f64) -> f64 {
    let (least, room) = crate::desk::by((280.0, 420.0), (220.0, 360.0));
    let max = (window_width - room).clamp(least, 520.0);
    if width.is_finite() {
        width.clamp(least, max)
    } else {
        least
    }
}

pub fn resize(width: f64, window_width: f64) {
    sidebar().lock().unwrap().width = bounded_width(width, window_width);
}

/// The current view mode.
pub fn mode() -> Mode {
    sidebar().lock().unwrap().mode
}

/// The drawer's open flag — the compact layout's only navigation surface.
pub fn drawer_open() -> bool {
    sidebar().lock().unwrap().drawer_open
}

/// Open or close the drawer directly (the host's Escape / backdrop paths).
pub fn set_drawer_open(open: bool) {
    let mut s = sidebar().lock().unwrap();
    s.drawer_open = open;
    if !open {
        s.menu_for = None;
        s.chat_menu = None;
    }
}

/// The live search query.
pub fn query() -> String {
    sidebar().lock().unwrap().query.clone()
}

/// The search field's live text (the TextInput's `changed` action). Returns
/// whether the query actually changed.
pub fn set_query(text: &str) -> bool {
    let mut s = sidebar().lock().unwrap();
    if s.query == text {
        return false;
    }
    s.query = text.to_owned();
    s.search_focused = true;
    true
}

/// Commit an in-progress rename with the field's text. A blank name clears
/// the override (the workspace shows its folder name again).
pub fn rename_commit(text: &str) -> Option<String> {
    let mut s = sidebar().lock().unwrap();
    let key = s.renaming.take()?;
    let name = text.trim();
    if name.is_empty() {
        s.names.remove(&key);
    } else {
        s.names.insert(key.clone(), name.to_owned());
    }
    Some(key)
}

/// What a rename calls this workspace, if it has been renamed.
pub fn renamed(root: &str) -> Option<String> {
    sidebar().lock().unwrap().names.get(root).cloned()
}

/// The key of the workspace being renamed, if any.
pub fn renaming() -> Option<String> {
    sidebar().lock().unwrap().renaming.clone()
}

/// The open overflow menu's group (key + its index in the last projection).
pub fn menu_for() -> Option<(usize, String)> {
    let s = sidebar().lock().unwrap();
    let key = s.menu_for.clone()?;
    let i = s.last_groups.iter().position(|g| g.key == key)?;
    Some((i, key))
}

/// Close the overflow menu or a chat's context menu (a click outside it).
pub fn close_menu() {
    let mut s = sidebar().lock().unwrap();
    s.menu_for = None;
    s.chat_menu = None;
    SORT_MENU.store(false, std::sync::atomic::Ordering::Relaxed);
}

/// What a chat's context menu offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChatMenu {
    /// The chat's index in the store's list.
    pub index: usize,
    /// Rename: `session/title.set` is advertised (the open chat too).
    pub rename: bool,
    /// Delete: where the row's × is offered (#18's rules).
    pub delete: bool,
}

/// The open chat context menu, if its chat is still listed and the menu
/// still offers something; a menu that no longer does is closed here (the
/// chrome asks every sync), never left open undrawn.
pub fn chat_menu(store: &Store) -> Option<ChatMenu> {
    sidebar().lock().unwrap().chat_menu.as_ref()?;
    // Session history's delete in flight is read before the sidebar lock
    // (the switcher reads ours under its own).
    let history_deleting = crate::screens::board3::host::state().switch.deleting.is_some();
    let mut s = sidebar().lock().unwrap();
    let id = s.chat_menu.clone()?;
    let menu = store.sessions().iter().position(|x| x.id == id).map(|index| ChatMenu {
        index,
        rename: rename_allowed(store, &s, &id),
        delete: delete_allowed(store, &s, &id, history_deleting),
    });
    let menu = menu.filter(|m| m.rename || m.delete);
    if menu.is_none() {
        s.chat_menu = None;
    }
    menu
}

/// Whether a chat can be renamed: the server advertises `session/title.set`.
pub fn rename_offered(store: &Store) -> bool {
    crate::screens::dialog::advertises(store, "session/title.set")
}

/// Whether the chat `id` may be renamed: advertised, and not the chat whose
/// delete is in flight.
fn rename_allowed(store: &Store, s: &SidebarUi, id: &str) -> bool {
    rename_offered(store) && s.deleting.as_deref() != Some(id)
}

/// #18 — whether the chat `id` may be asked about for deletion: never the
/// open chat, only when `session/delete` is advertised, one at a time.
fn delete_allowed(store: &Store, s: &SidebarUi, id: &str, history_deleting: bool) -> bool {
    store.active_session().as_deref() != Some(id)
        && crate::screens::board3::switcher::delete_offered(store)
        && s.deleting.is_none()
        && !history_deleting
}

/// The chat being renamed in its row, if any.
pub fn renaming_chat() -> Option<String> {
    sidebar().lock().unwrap().renaming_chat.clone()
}

/// The chat being renamed, if it is still listed. A rename whose chat left
/// the list (deleted, or dropped by a catalog read) has no field any more:
/// it is abandoned here, so it never holds the keyboard.
pub fn live_rename(store: &Store) -> Option<String> {
    let mut s = sidebar().lock().unwrap();
    let id = s.renaming_chat.clone()?;
    if store.sessions().iter().any(|x| x.id == id) {
        return Some(id);
    }
    s.renaming_chat = None;
    s.chat_title.clear();
    s.chat_title_item = None;
    None
}

/// The rename field's live text (its `changed` action).
pub fn set_chat_title(text: &str) {
    let mut s = sidebar().lock().unwrap();
    if s.renaming_chat.is_some() {
        s.chat_title = text.to_owned();
    }
}

/// The rename field's text (the row's field follows it).
pub fn chat_title() -> String {
    sidebar().lock().unwrap().chat_title.clone()
}

/// Consume a pending focus request for the rename field (the row takes it).
pub fn take_focus_chat_title() -> bool {
    std::mem::take(&mut sidebar().lock().unwrap().focus_chat_title)
}

/// The list item whose rename field holds the keys.
pub fn chat_title_item() -> Option<usize> {
    sidebar().lock().unwrap().chat_title_item
}

/// The rename field in list item `item` took the keys.
pub fn set_chat_title_item(item: usize) {
    let mut s = sidebar().lock().unwrap();
    if s.renaming_chat.is_some() {
        s.chat_title_item = Some(item);
    }
}

/// Commit the chat rename with the field's text: the `(id, title)` to send,
/// or `None` when there is nothing to send (a blank or unchanged name keeps
/// the title; so does a server that stopped advertising the rename).
pub fn rename_chat_commit(store: &Store, text: &str) -> Option<(String, String)> {
    let mut s = sidebar().lock().unwrap();
    let id = s.renaming_chat.take()?;
    s.chat_title.clear();
    s.chat_title_item = None;
    let title = text.trim();
    let current = store.sessions().into_iter().find(|x| x.id == id)?.title;
    if title.is_empty() || current.as_deref().map(str::trim) == Some(title) || !rename_allowed(store, &s, &id) {
        return None;
    }
    Some((id, title.to_owned()))
}

/// Consume a pending search-focus request (the host focuses the field).
pub fn take_focus_search() -> bool {
    std::mem::take(&mut sidebar().lock().unwrap().focus_search)
}

/// Consume a pending `workspace.add` request (the host opens the browser).
pub fn take_add_request() -> bool {
    std::mem::take(&mut sidebar().lock().unwrap().add_requested)
}

// ------------------------------------------------------------ the projection

/// A session's work state — the web's `BackgroundSessionState`
/// (`background-session-status.ts:4-5`), with the board's labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Idle,
    Running,
    Waiting,
    Done,
    Failed,
}

impl Status {
    /// The accessible label (`defaultStatusLabel`, ProductSidebar.tsx:1336-1347,
    /// with the board's "Done" for completed).
    pub fn label(self) -> &'static str {
        match self {
            Status::Idle => "Idle",
            Status::Running => "Running",
            Status::Waiting => "Waiting for input",
            Status::Done => "Done",
            Status::Failed => "Failed",
        }
    }
}

/// One drawn row of the sidebar tree, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// A workspace header: `group` indexes [`Projection::groups`].
    Group {
        group: usize,
        label: String,
        count: usize,
        expanded: bool,
        menu_open: bool,
    },
    /// A session row. `store_index` is the session's index in the store's
    /// list (the `thread.open` contract). `matched` is the CHAR range of the
    /// search hit inside `title`, when a query is active.
    Session {
        store_index: usize,
        title: String,
        time: String,
        status: Status,
        selected: bool,
        matched: Option<(usize, usize)>,
        /// A29 — the Session holds a `/btw` aside and is NOT the one on
        /// screen (the operator's 2026-10-02 decision: a small marker on its
        /// row while you are on another Session).
        aside: Option<octoscode_store::domains::btw::Mark>,
        /// #18 — the row's delete control.
        delete: RowDelete,
        /// The title is a field (the chat is being renamed).
        renaming: bool,
    },
    /// A grey empty-state line.
    Note(String),
    /// The "Clear search" link.
    ClearSearch,
    /// The hairline between groups while searching (boards 3/4).
    Divider,
}

/// #18 — what a chat row's trailing delete control shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowDelete {
    /// No control: the open chat, or `session/delete` is not advertised.
    None,
    /// The × that asks first.
    Offered,
    /// The in-place "Delete? Cancel Delete" confirmation.
    Confirming,
    /// The delete is in flight ("Deleting…").
    Deleting,
}

/// The whole drawn sidebar tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Projection {
    pub groups: Vec<GroupKey>,
    pub rows: Vec<Row>,
}

/// One session as the projection sees it.
struct Item {
    store_index: usize,
    id: String,
    title: String,
    updated_ms: Option<u64>,
    group: String,
}

/// The current time, ms since the epoch (the relative-time clock).
pub fn now_ms() -> u64 {
    crate::screens::recents::now_ms()
}

/// Project the store + the sidebar UI state onto the drawn tree, and record
/// the group order for the index-addressed workspace actions.
pub fn project(store: &Store, now: u64) -> Projection {
    project_recorded(store, now, &recent_paths())
}

/// [`project`] with the remembered workspaces passed in (hermetic tests).
pub fn project_recorded(store: &Store, now: u64, recents: &[String]) -> Projection {
    let ui = sidebar().lock().unwrap().clone();
    let proj = project_with(store, &ui, now, recents);
    sidebar().lock().unwrap().last_groups = proj.groups.clone();
    proj
}

/// The remembered workspaces (the web's recents), newest first.
fn recent_paths() -> Vec<String> {
    let storage = crate::screens::recents::store();
    crate::screens::recents::load_recent_workspaces(
        &*storage,
        &crate::screens::recents::endpoint(),
    )
    .into_iter()
    .map(|w| w.path)
    .collect()
}

/// The PURE projection (tests drive it with an explicit UI state and clock).
pub fn project_with(store: &Store, ui: &SidebarUi, now: u64, recents: &[String]) -> Projection {
    let sessions = store.sessions();
    let active = store.active_session();
    let fallback_root = active
        .as_deref()
        .and_then(|a| store.domains.session.workspace_root(a))
        .or_else(|| std::env::var("OCTOS_WORKSPACE_CWD").ok().filter(|s| !s.trim().is_empty()));

    let items: Vec<Item> = sessions
        .iter()
        .enumerate()
        .map(|(i, s)| Item {
            store_index: i,
            id: s.id.clone(),
            title: title_for(store, s),
            // A22 row 228 — the merged row's recency is the later of the
            // server's `updated_at` and this app's last open
            // (`mergeWorkspaceSessionRows`, workspace-session-catalog.ts:121,
            // :131), so the Session just opened is on top.
            updated_ms: s
                .updated_at
                .as_deref()
                .and_then(parse_rfc3339_ms)
                .max(store.domains.session.last_opened_ms(&s.id)),
            // The workspace the Session was opened in, else the one whose
            // attested catalog listed it (`:183-224`, one state per path),
            // else the active Session's.
            group: store
                .domains
                .session
                .workspace_root(&s.id)
                .or_else(|| store.domains.session.listed_root(&s.id))
                .or_else(|| fallback_root.clone())
                .unwrap_or_default(),
        })
        .filter(|it| !ui.hidden.contains(&it.group))
        .collect();

    // Groups: every workspace a session lives in, plus the remembered ones.
    let mut keys: Vec<String> = Vec::new();
    for it in &items {
        if !keys.contains(&it.group) {
            keys.push(it.group.clone());
        }
    }
    for path in recents {
        if !keys.contains(path) && !ui.hidden.contains(path) {
            keys.push(path.clone());
        }
    }
    // Recent: the group with the newest session first; groups with no dated
    // session keep their first-seen order after the dated ones.
    let newest = |key: &str| {
        items
            .iter()
            .filter(|it| it.group == key)
            .filter_map(|it| it.updated_ms)
            .max()
    };
    let mut keyed: Vec<(usize, Option<u64>, String)> =
        keys.into_iter().enumerate().map(|(i, k)| (i, newest(&k), k)).collect();
    keyed.sort_by(|a, b| match (a.1, b.1) {
        _ if ui.sort == Sort::Fixed => a.0.cmp(&b.0),
        (Some(x), Some(y)) => match ui.sort {
            Sort::Recent => y.cmp(&x),
            Sort::Oldest => x.cmp(&y),
            Sort::Fixed => std::cmp::Ordering::Equal,
        },
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.0.cmp(&b.0),
    });
    let groups: Vec<GroupKey> = keyed
        .into_iter()
        .map(|(_, _, key)| GroupKey {
            label: ui
                .names
                .get(&key)
                .cloned()
                .unwrap_or_else(|| group_label(&key)),
            path: (!key.is_empty()).then(|| key.clone()),
            key,
        })
        .collect();

    // A22 row 236 — a background record shows its OWN state.
    let delete_offered = crate::screens::board3::switcher::delete_offered(store);
    let status_of = |it: &Item| row_status(store, &it.id, active.as_deref());
    let query = ui.query.trim().to_owned();
    let row_of = |it: &Item, matched: Option<(usize, usize)>| Row::Session {
        store_index: it.store_index,
        title: it.title.clone(),
        time: it
            .updated_ms
            .map(|t| {
                if crate::desk::active() && !crate::i18n::is_zh() {
                    mac_list_date(t, now)
                } else {
                    relative_label(t, now)
                }
            })
            .unwrap_or_default(),
        status: status_of(it),
        selected: active.as_deref() == Some(it.id.as_str()),
        matched,
        aside: (active.as_deref() != Some(it.id.as_str()))
            .then(|| store.domains.btw.mark(&it.id))
            .flatten(),
        renaming: ui.renaming_chat.as_deref() == Some(it.id.as_str()),
        delete: if active.as_deref() == Some(it.id.as_str()) || !delete_offered {
            RowDelete::None
        } else if ui.deleting.as_deref() == Some(it.id.as_str()) {
            RowDelete::Deleting
        } else if ui.deleting.is_some() {
            // One delete at a time: no × that would do nothing.
            RowDelete::None
        } else if ui.confirm_delete.as_deref() == Some(it.id.as_str()) {
            RowDelete::Confirming
        } else {
            RowDelete::Offered
        },
    };
    fn ordered_by(sort: Sort, mut v: Vec<&Item>) -> Vec<&Item> {
        v.sort_by(|a, b| match (a.updated_ms, b.updated_ms) {
            _ if sort == Sort::Fixed => a.store_index.cmp(&b.store_index),
            (Some(x), Some(y)) => match sort {
                Sort::Recent => y.cmp(&x),
                Sort::Oldest => x.cmp(&y),
                Sort::Fixed => std::cmp::Ordering::Equal,
            },
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.store_index.cmp(&b.store_index),
        });
        v
    }

    let mut rows = Vec::new();
    match ui.mode {
        Mode::Flat => {
            let all = ordered_by(ui.sort, items.iter().collect());
            if query.is_empty() {
                rows.extend(all.into_iter().map(|it| row_of(it, None)));
                if rows.is_empty() {
                    rows.push(Row::Note(tr("No chats yet.").to_owned()));
                }
            } else {
                let hits: Vec<Row> = all
                    .into_iter()
                    .filter_map(|it| find_ci(&it.title, &query).map(|m| row_of(it, Some(m))))
                    .collect();
                if hits.is_empty() {
                    rows.push(Row::Note(tr1("No chats match \u{201c}{value0}\u{201d}", &query)));
                    rows.push(Row::ClearSearch);
                } else {
                    rows.extend(hits);
                }
            }
        }
        Mode::Grouped => {
            let mut any_miss = false;
            for (gi, g) in groups.iter().enumerate() {
                let members = ordered_by(ui.sort, items.iter().filter(|it| it.group == g.key).collect());
                let expanded = !ui.collapsed.contains(&g.key);
                if !query.is_empty() && gi > 0 {
                    rows.push(Row::Divider);
                }
                rows.push(Row::Group {
                    group: gi,
                    label: g.label.clone(),
                    count: members.len(),
                    expanded: expanded || !query.is_empty(),
                    menu_open: ui.menu_for.as_deref() == Some(g.key.as_str()),
                });
                if query.is_empty() {
                    if !expanded {
                        continue;
                    }
                    if members.is_empty() {
                        rows.push(Row::Note(tr("No chats yet.").to_owned()));
                    }
                    rows.extend(members.into_iter().map(|it| row_of(it, None)));
                } else {
                    let hits: Vec<Row> = members
                        .into_iter()
                        .filter_map(|it| {
                            find_ci(&it.title, &query).map(|m| row_of(it, Some(m)))
                        })
                        .collect();
                    if hits.is_empty() {
                        any_miss = true;
                        rows.push(Row::Note(tr_with(
                            "No chats in {value0} match \u{201c}{value1}\u{201d}",
                            &[("value0", &g.label), ("value1", &query)],
                        )));
                    } else {
                        rows.extend(hits);
                    }
                }
            }
            if groups.is_empty() {
                rows.push(Row::Note(if query.is_empty() {
                    tr("No chats yet.").to_owned()
                } else {
                    tr1("No chats match \u{201c}{value0}\u{201d}", &query)
                }));
                any_miss = !query.is_empty();
            }
            if any_miss {
                rows.push(Row::ClearSearch);
            }
        }
    }
    Projection { groups, rows }
}

/// The row title: the web's sidebar projection keeps title, then last prompt
/// (`workspace-session-catalog.ts:120`); a session with neither is a "New
/// chat" (`ProductSidebar.tsx:1223`, the board's copy).
fn title_of(s: &octoscode_store::Session) -> String {
    s.label_stem().unwrap_or_else(|| tr("New chat").to_owned())
}

/// [`title_of`] that, on a desktop, won't call a chat new while its transcript
/// shows otherwise (the list that would name it can arrive after its history):
/// the first prompt's first line names it.
pub fn title_for(store: &Store, s: &octoscode_store::Session) -> String {
    if s.label_stem().is_none() && crate::desk::active() {
        let entries = store.domains.session.timeline.entries(&s.id);
        let first = entries.iter().find(|e| e.kind == octoscode_store::timeline::EntryKind::USER_MESSAGE);
        if let Some(line) = first.and_then(|e| e.text.lines().map(str::trim).find(|l| !l.is_empty())) {
            return line.to_owned();
        }
    }
    title_of(s)
}

/// A group's display label: the workspace folder name (`workspaceName`,
/// `workspace-recents.ts:81-85`), or "Sessions" when the path is unknown.
fn group_label(key: &str) -> String {
    if key.is_empty() {
        tr("Sessions").to_owned()
    } else {
        crate::screens::recents::workspace_name(key)
    }
}

/// The per-session status, the web's precedence
/// (`backgroundSessionState`, background-session-status.ts:8-27):
/// waiting > running > the newest settled turn (completed / failed) > idle.
pub fn session_status(store: &Store, id: &str, active: Option<&str>) -> Status {
    let is_active = active == Some(id);
    // A20 (parity row 250): Waiting is THIS Session's own interaction — an
    // approval or question whose recorded origin is `id`, selected or not
    // (a blocked background Session surfaces without selection,
    // `session-record-manager.ts:351-357`). Before, ANY pending approval made
    // the SELECTED row read Waiting (Session X's wait shown as Y's), and X's
    // own row did not.
    if store.domains.approval.waiting(id) {
        return Status::Waiting;
    }
    let listed_running = store
        .sessions()
        .iter()
        .any(|s| s.id == id && s.active_turn);
    // A22 row 236 — the active Session's OWN live turn (a background
    // Session's turn never makes the selected row read "running").
    if listed_running || (is_active && store.domains.turn.in_flight_in(id) > 0) {
        return Status::Running;
    }
    // The newest TERMINAL turn of this session's timeline decides
    // (`terminal = timeline.findLast(latestTurnOutcome)`,
    // SessionSidebar.tsx:65-98): completed -> completed, anything else ->
    // failed (an interrupted turn reads "Stopped", `terminal_label`).
    // A22 row 236 — the Session's terminals in arrival order decide when
    // they are known (a turn with no transcript rows has a terminal too, and
    // later generic activity of an older turn never changes the answer).
    if let Some((_, outcome)) = store.domains.turn.latest_terminal(id) {
        return if outcome == "completed" { Status::Done } else { Status::Failed };
    }
    let entries = store.domains.session.timeline.entries(id);
    let mut seen: Vec<String> = Vec::new();
    for e in entries.iter().rev() {
        let Some(turn) = e.turn_id.as_deref() else { continue };
        if seen.iter().any(|t| t == turn) {
            continue;
        }
        seen.push(turn.to_owned());
        match store.domains.turn.terminal(turn).as_deref() {
            Some("completed") => return Status::Done,
            Some(_) => return Status::Failed,
            None => {}
        }
    }
    Status::Idle
}

/// A22 row 236 — a background Session's visible state: the web's
/// `BackgroundSessionSnapshot` (`use-octos-session.ts:199-214`), published
/// for every record that is not the selected one (`publishBackgroundTurns`,
/// `:2714-2763`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Background {
    pub session_id: String,
    /// `backgroundSessionState(queue, waiting, timeline)`.
    pub state: Status,
    pub active_turn_id: Option<String>,
    /// The record's queued prompts (`queue.pending.length`).
    pub queued_count: usize,
    /// Activity arrived while it was not selected (`record.unread`).
    pub unread: bool,
    /// Its own interaction ledger holds a pending approval or question.
    pub waiting: bool,
}

/// The record's own pending interaction (`record.interactions
/// .waitingSnapshot().length > 0`): A20's ledger answers for THIS Session's
/// own key — an actionable approval or an outstanding question whose
/// recorded origin is `id`.
pub fn waiting_for(store: &Store, id: &str) -> bool {
    store.domains.approval.waiting(id)
}

/// `backgroundSessionState(queue, waiting, timeline)`
/// (`background-session-status.ts:9-28`): waiting first; then the record's
/// OWN live work (an active or queued prompt); then its LATEST real
/// terminal — completed or failed — regardless of later generic activity;
/// else idle. A held turn whose outcome recovery could not prove is
/// "failed" (`use-octos-session.ts:2729-2735`).
pub fn background_state(store: &Store, id: &str) -> Status {
    if waiting_for(store, id) {
        return Status::Waiting;
    }
    let queue = store.domains.composer.snapshot(id);
    if let Some(active) = &queue.active {
        let lost = store.domains.composer.recovery(id).is_some_and(|r| {
            r.turn_id == active.turn_id && r.phase != octoscode_store::domains::composer::RecoveryPhase::Checking
        });
        return if lost { Status::Failed } else { Status::Running };
    }
    if !queue.pending.is_empty() {
        return Status::Running;
    }
    // Only a REAL terminal: a stopped or rate-limited turn (`info`) is
    // passed over for the one before it.
    match store.domains.turn.latest_real_terminal(id) {
        Some((_, outcome)) if outcome == "completed" => Status::Done,
        Some(_) => Status::Failed,
        None => Status::Idle,
    }
}

/// The snapshot for one background record (`publishBackgroundTurns`).
pub fn background_snapshot(store: &Store, id: &str) -> Background {
    let queue = store.domains.composer.snapshot(id);
    Background {
        session_id: id.to_owned(),
        state: background_state(store, id),
        active_turn_id: queue.active.map(|t| t.turn_id),
        queued_count: queue.pending.len(),
        unread: store.domains.session.unread(id),
        waiting: waiting_for(store, id),
    }
}

/// Every background record: the records of this connection that are not
/// the active Session, oldest open first.
pub fn background_sessions(store: &Store) -> Vec<Background> {
    let active = store.active_session();
    store
        .domains
        .session
        .records()
        .into_iter()
        .filter(|id| active.as_deref() != Some(id.as_str()))
        .map(|id| background_snapshot(store, &id))
        .collect()
}

/// The status label a row's dot carries (the web's visually-hidden
/// `statusLabel`): a background record's own words
/// (`backgroundSessionStatus`, `SessionSidebar.tsx:251-264`), else the
/// foreground's (`:70-98`).
pub fn status_label(status: Status, background: bool) -> &'static str {
    match (status, background) {
        (Status::Running, true) => "Working in background",
        (Status::Done, true) => "Completed in background",
        (Status::Failed, true) => "Background turn failed",
        (Status::Running, false) => "Working",
        (Status::Done, false) => "Completed",
        (Status::Failed, false) => "Failed",
        (Status::Waiting, _) => "Waiting for input",
        (Status::Idle, _) => "Idle",
    }
}

/// Which status a row shows: the active Session's own (the foreground,
/// [`session_status`]); a background RECORD's own state
/// ([`background_state`], `SessionSidebar.tsx:163-176`); any other row
/// keeps the store's signals.
pub fn row_status(store: &Store, id: &str, active: Option<&str>) -> Status {
    if active != Some(id) && store.domains.session.is_record(id) {
        background_state(store, id)
    } else {
        session_status(store, id, active)
    }
}

/// Case-insensitive substring search, returning the CHAR range of the first
/// hit in `hay` (so the chrome can split the title around the highlight).
pub fn find_ci(hay: &str, needle: &str) -> Option<(usize, usize)> {
    let fold = |c: char| c.to_lowercase().next().unwrap_or(c);
    let h: Vec<char> = hay.chars().map(fold).collect();
    let n: Vec<char> = needle.chars().map(fold).collect();
    if n.is_empty() || n.len() > h.len() {
        return None;
    }
    (0..=h.len() - n.len())
        .find(|&i| h[i..i + n.len()] == n[..])
        .map(|i| (i, i + n.len()))
}

/// Split `text` into (before, hit, after) by a CHAR range.
pub fn split_chars(text: &str, range: (usize, usize)) -> (String, String, String) {
    let chars: Vec<char> = text.chars().collect();
    let (a, b) = (range.0.min(chars.len()), range.1.min(chars.len()));
    (
        chars[..a].iter().collect(),
        chars[a..b].iter().collect(),
        chars[b..].iter().collect(),
    )
}

/// The web's `formatRelativeTime` (relative-time.ts:1-17), bucket for
/// bucket: now / Nm / Nh / Nd / a short date. (The board's "Yesterday" is the
/// image's copy; the native label follows the web, "1d".)
pub fn relative_label(then_ms: u64, now_ms: u64) -> String {
    let elapsed = now_ms.saturating_sub(then_ms);
    const MIN: u64 = 60_000;
    const HOUR: u64 = 3_600_000;
    const DAY: u64 = 86_400_000;
    // A24: the web prints these buckets without t() ("3d" in its Chinese
    // UI too); natively they read 刚刚 / N 分钟前 / N 小时前 / N 天前.
    if elapsed < MIN {
        crate::i18n::tr("now").to_owned()
    } else if elapsed < HOUR {
        crate::i18n::tr1("{value0}m", &(elapsed / MIN).to_string())
    } else if elapsed < DAY {
        crate::i18n::tr1("{value0}h", &(elapsed / HOUR).to_string())
    } else if elapsed < 7 * DAY {
        crate::i18n::tr1("{value0}d", &(elapsed / DAY).to_string())
    } else {
        short_date(then_ms)
    }
}

/// What a Mac's list says for a time: today's clock, Yesterday, then a date,
/// with the year when it is not this one.
pub(crate) fn mac_list_date(then_ms: u64, now_ms: u64) -> String {
    const DAY: i64 = 86_400_000;
    let at = std::time::UNIX_EPOCH + std::time::Duration::from_millis(then_ms);
    let offset = crate::flow::local_offset_secs(at) * 1000;
    let then = then_ms as i64 + offset;
    let now = now_ms as i64 + offset;
    let (then_day, now_day) = (then.div_euclid(DAY), now.div_euclid(DAY));
    if then_day >= now_day {
        let minutes = then.rem_euclid(DAY) / 60_000;
        let (h24, min) = (minutes / 60, minutes % 60);
        let (h12, half) = match h24 {
            0 => (12, "AM"),
            1..=11 => (h24, "AM"),
            12 => (12, "PM"),
            _ => (h24 - 12, "PM"),
        };
        return format!("{h12}:{min:02} {half}");
    }
    if then_day + 1 == now_day {
        return "Yesterday".to_owned();
    }
    let (year, _, _) = civil_from_days(then_day);
    let (this_year, _, _) = civil_from_days(now_day);
    let date = short_date(then.max(0) as u64);
    if year == this_year { date } else { format!("{date}, {year}") }
}

/// "Oct 1" for a timestamp (UTC civil date; no locale data in the app).
fn short_date(ms: u64) -> String {
    let days = (ms / 86_400_000) as i64;
    let (_, m, d) = civil_from_days(days);
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    // The web's Intl short month + day in the interface language ("10月1日").
    if crate::i18n::is_zh() {
        return format!("{m}月{d}日");
    }
    format!("{} {}", MONTHS[(m - 1) as usize], d)
}

/// Parse an RFC 3339 timestamp (`2026-10-01T15:39:00Z`, `…+02:00`, optional
/// fraction) to ms since the epoch. `None` for anything else — the web's
/// `Date.parse` NaN, which shows no time.
pub fn parse_rfc3339_ms(s: &str) -> Option<u64> {
    let s = s.trim();
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || !(b[10] == b'T' || b[10] == b' ') {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, se) = (num(11..13)?, num(14..16)?, num(17..19)?);
    let mut rest = &s[19..];
    let mut frac_ms = 0i64;
    if let Some(r) = rest.strip_prefix('.') {
        let digits: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
        rest = &r[digits.len()..];
        let ms = format!("{:0<3}", &digits[..digits.len().min(3)]);
        frac_ms = ms.parse().unwrap_or(0);
    }
    let offset_s = if rest.is_empty() || rest == "Z" || rest == "z" {
        0
    } else {
        let sign = match rest.as_bytes()[0] {
            b'+' => 1,
            b'-' => -1,
            _ => return None,
        };
        let oh = rest.get(1..3)?.parse::<i64>().ok()?;
        let om = rest.get(4..6)?.parse::<i64>().ok()?;
        sign * (oh * 3600 + om * 60)
    };
    let days = days_from_civil(y, mo, d);
    let secs = days * 86_400 + h * 3600 + mi * 60 + se - offset_s;
    (secs >= 0).then(|| (secs * 1000 + frac_ms) as u64)
}

/// Format ms since the epoch as RFC 3339 UTC (`2026-10-01T15:39:00Z`) — the
/// shape `session/list` carries in `updated_at` (seeds and tests).
pub fn rfc3339_from_ms(ms: u64) -> String {
    let secs = (ms / 1000) as i64;
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Howard Hinnant's days-from-civil (proleptic Gregorian, UTC).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The inverse of [`days_from_civil`].
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

// ------------------------------------------------------------------ bindings

/// Resolve one of this module's binding ids (JSON only — a card never receives
/// a Rust type).
pub fn query_binding(ctx: &Ctx<'_>, id: &str) -> Option<Value> {
    let s = sidebar().lock().unwrap().clone();
    Some(match id {
        "sidebar.mode" => json!(s.mode.id()),
        "sidebar.sort" => json!(s.sort.label()),
        "sidebar.query" => json!(s.query),
        "sidebar.search_focused" => json!(s.search_focused),
        "sidebar.drawer_open" => json!(s.drawer_open),
        "sidebar.menu_for" => match &s.menu_for {
            Some(w) => json!(w),
            None => Value::Null,
        },
        "sidebar.groups" => {
            let p = project_with(ctx.store, &s, now_ms(), &[]);
            json!(p.groups.iter().map(|g| g.label.clone()).collect::<Vec<_>>())
        }
        "sidebar.search.count" => {
            let p = project_with(ctx.store, &s, now_ms(), &[]);
            json!(if s.query.trim().is_empty() {
                0
            } else {
                p.rows
                    .iter()
                    .filter(|r| matches!(r, Row::Session { .. }))
                    .count()
            })
        }
        _ => return None,
    })
}

// ------------------------------------------------------------------- actions

/// What a sidebar action means. UI-local effects are already applied when
/// [`resolve`] returns; the protocol ones are performed by the caller, which
/// owns the runtime + conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// `session.open` — open the session at the store `index`.
    OpenSession { index: usize },
    /// `new_chat` — mint a fresh session (the router's `session.new`).
    NewChat,
    /// `workspace.new_chat_here` — a fresh session in a workspace. `path` is
    /// the cwd the session opens with (`None` = the server's default).
    NewChatInWorkspace { workspace: String, path: Option<String> },
    /// `workspace.add` — open the folder browser (the host docks it).
    AddWorkspace,
    /// `session.delete.confirm` — `session/delete` the chat `id` (the
    /// caller reports back through [`delete_finished`]).
    DeleteSession { id: String },
    /// Applied UI-local; nothing for the caller to perform.
    Applied,
    /// The id was not one of this screen's.
    Unhandled(String),
}

impl Effect {
    pub fn is_unhandled(&self) -> bool {
        matches!(self, Effect::Unhandled(_))
    }
}

/// Route one action id to its effect, applying the UI-local half here.
pub fn resolve(action: &str, index: usize, ctx: &Ctx<'_>) -> Effect {
    // #18 — Session history's delete in flight holds the one slot too (read
    // before the sidebar lock: the switcher reads ours under its own).
    let history_deleting = (action.starts_with("session.delete") || action == "session.menu")
        && crate::screens::board3::host::state().switch.deleting.is_some();
    let mut s = sidebar().lock().unwrap();
    let group = s.last_groups.get(index).cloned();
    match action {
        "session.open" => {
            // Opening from the drawer closes it (the web's compact surface
            // dismisses on select).
            s.drawer_open = false;
            s.menu_for = None;
            s.chat_menu = None;
            s.confirm_delete = None;
            Effect::OpenSession { index }
        }
        "new_chat" => {
            s.drawer_open = false;
            s.menu_for = None;
            s.confirm_delete = None;
            Effect::NewChat
        }
        // #18 — Session history's A8 rules, row for row: only when
        // `session/delete` is advertised, never the open chat, one delete
        // at a time, and always an explicit confirmation first.
        "session.delete" => {
            let store = ctx.store;
            let Some(id) = store.sessions().get(index).map(|x| x.id.clone()) else {
                return Effect::Unhandled(format!("{action}[{index}]"));
            };
            if delete_allowed(store, &s, &id, history_deleting) {
                s.menu_for = None;
                s.chat_menu = None;
                s.confirm_delete = Some(id);
            }
            Effect::Applied
        }
        // A chat row's context menu: opened only when it offers something
        // (Rename when advertised, Delete where the row's × is). Asking on
        // another row moves it there; on the same row it stays open (the
        // host re-anchors it at the new press).
        "session.menu" => {
            let store = ctx.store;
            let Some(id) = store.sessions().get(index).map(|x| x.id.clone()) else {
                return Effect::Unhandled(format!("{action}[{index}]"));
            };
            if rename_allowed(store, &s, &id) || delete_allowed(store, &s, &id, history_deleting) {
                s.menu_for = None;
                s.renaming = None;
                s.renaming_chat = None;
                SORT_MENU.store(false, std::sync::atomic::Ordering::Relaxed);
                s.chat_menu = Some(id);
            } else {
                // A row with nothing to offer: the open menu just closes.
                s.chat_menu = None;
            }
            Effect::Applied
        }
        // The title becomes a field in its row, seeded with the chat's own
        // title: an untitled chat (its row showing the last prompt, or "New
        // chat") starts empty. Keeping the title sends nothing.
        "session.rename" => {
            let store = ctx.store;
            let Some(chat) = store.sessions().get(index).cloned() else {
                return Effect::Unhandled(format!("{action}[{index}]"));
            };
            s.chat_menu = None;
            if rename_allowed(store, &s, &chat.id) {
                if s.confirm_delete.as_deref() == Some(chat.id.as_str()) {
                    s.confirm_delete = None;
                }
                s.chat_title = chat.title.as_deref().map(str::trim).unwrap_or_default().to_owned();
                s.renaming_chat = Some(chat.id);
                s.focus_chat_title = true;
                s.chat_title_item = None;
            }
            Effect::Applied
        }
        "session.rename.cancel" => {
            s.renaming_chat = None;
            s.chat_title.clear();
            s.chat_title_item = None;
            Effect::Applied
        }
        "session.delete.cancel" => {
            s.confirm_delete = None;
            Effect::Applied
        }
        "session.delete.confirm" => {
            let Some(id) = s.confirm_delete.take() else { return Effect::Applied };
            let store = ctx.store;
            if s.deleting.is_some()
                || history_deleting
                || store.active_session().as_deref() == Some(id.as_str())
                || !crate::screens::board3::switcher::delete_offered(store)
            {
                return Effect::Applied;
            }
            s.deleting = Some(id.clone());
            Effect::DeleteSession { id }
        }
        "workspace.new_chat_here" => {
            s.menu_for = None;
            s.drawer_open = false;
            s.confirm_delete = None;
            match group {
                Some(g) => Effect::NewChatInWorkspace { workspace: g.label, path: g.path },
                None => Effect::Unhandled(format!("{action}[{index}]")),
            }
        }
        "workspace.toggle" => match group {
            Some(g) => {
                if !s.collapsed.remove(&g.key) {
                    s.collapsed.insert(g.key);
                }
                s.menu_for = None;
                Effect::Applied
            }
            None => Effect::Unhandled(format!("{action}[{index}]")),
        },
        "workspace.add" => {
            s.menu_for = None;
            s.add_requested = true;
            Effect::AddWorkspace
        }
        "workspace.rename" => match group {
            Some(g) => {
                s.menu_for = None;
                s.renaming = Some(g.key);
                Effect::Applied
            }
            None => Effect::Unhandled(format!("{action}[{index}]")),
        },
        "workspace.rename.cancel" => {
            s.renaming = None;
            Effect::Applied
        }
        "workspace.remove" => match group {
            Some(g) => {
                s.hidden.insert(g.key.clone());
                s.collapsed.remove(&g.key);
                if s.menu_for.as_deref() == Some(g.key.as_str()) {
                    s.menu_for = None;
                }
                Effect::Applied
            }
            None => Effect::Unhandled(format!("{action}[{index}]")),
        },
        "workspace.menu" => match group {
            Some(g) => {
                s.menu_for = match &s.menu_for {
                    // Re-clicking the same row closes it.
                    Some(cur) if *cur == g.key => None,
                    _ => Some(g.key),
                };
                Effect::Applied
            }
            None => Effect::Unhandled(format!("{action}[{index}]")),
        },
        "sidebar.mode.grouped" => {
            s.mode = Mode::Grouped;
            Effect::Applied
        }
        "sidebar.mode.flat" => {
            s.mode = Mode::Flat;
            s.menu_for = None;
            Effect::Applied
        }
        "sidebar.sort" if crate::desk::active() => {
            SORT_MENU.fetch_xor(true, std::sync::atomic::Ordering::Relaxed);
            Effect::Applied
        }
        "sidebar.sort" => {
            s.sort = match s.sort {
                Sort::Recent => Sort::Oldest,
                Sort::Oldest => Sort::Fixed,
                Sort::Fixed => Sort::Recent,
            };
            Effect::Applied
        }
        "search.focus" => {
            s.search_focused = true;
            Effect::Applied
        }
        "search.clear" => {
            // Fail-closed on clear too: an empty query restores EVERY row.
            s.query.clear();
            s.search_focused = false;
            Effect::Applied
        }
        "drawer.open" => {
            s.drawer_open = true;
            Effect::Applied
        }
        "sidebar.collapse" => {
            s.rail = true;
            s.menu_for = None;
            s.confirm_delete = None;
            s.chat_menu = None;
            s.renaming_chat = None;
            Effect::Applied
        }
        "sidebar.expand" => {
            s.rail = false;
            Effect::Applied
        }
        "search.open" => {
            // The rail's magnifier: expand, then focus Search chats.
            s.rail = false;
            s.search_focused = true;
            s.focus_search = true;
            Effect::Applied
        }
        "drawer.close" => {
            s.drawer_open = false;
            s.search_focused = false;
            s.menu_for = None;
            s.confirm_delete = None;
            s.chat_menu = None;
            s.renaming_chat = None;
            Effect::Applied
        }
        other => Effect::Unhandled(other.to_owned()),
    }
}

/// #18 — the plain lead of a failed chat delete (the server's message is
/// the toast's cause).
pub const DELETE_FAILED: &str = "Couldn't delete that chat.";

/// #18 — the chat delete in flight, if any (Session history holds off
/// while it runs: one `session/delete` at a time across both surfaces).
pub fn deleting() -> Option<String> {
    sidebar().lock().unwrap().deleting.clone()
}

/// #18 — a `session.delete.confirm` came back. Success needs nothing more:
/// the delete already took the chat out of the store, so its row is gone. A
/// failure keeps the row and says why.
pub fn delete_finished(id: &str, result: Result<(), String>) {
    {
        let mut s = sidebar().lock().unwrap();
        if s.deleting.as_deref() == Some(id) {
            s.deleting = None;
        }
    }
    if let Err(cause) = result {
        crate::screens::toasts::push(tr(DELETE_FAILED), &cause);
    }
}

/// The plain lead of a failed chat rename (the server's message is the
/// toast's cause).
pub const RENAME_FAILED: &str = "Couldn't rename that chat.";

/// Send a chat rename (`session/title.set`). On success the chat reads the
/// title the server kept everywhere it is named (this sidebar, the header,
/// Session history's loaded catalog); a failure changes nothing and returns
/// the server's message.
pub async fn rename_session(conv: &crate::flow::Conversation, id: &str, title: &str) -> Result<(), String> {
    let r = conv
        .client()
        .call::<octoscode_client::domains::session::SessionTitleSet>(octos_ui_protocol::ui_protocol::SessionTitleSetParams {
            session_id: id.to_owned(),
            title: title.to_owned(),
        })
        .await;
    match r {
        Ok(kept) => {
            let title = if kept.title.trim().is_empty() { title } else { kept.title.as_str() };
            conv.store.domains.session.set_title(id, title);
            if let Some(rows) = crate::screens::board3::host::state().switch.catalog.as_mut() {
                for row in rows.iter_mut().filter(|r| r.target.session == id) {
                    row.title = title.to_owned();
                }
            }
            Ok(())
        }
        Err(e) => Err(match &e {
            octoscode_client::ClientError::Rpc { error, .. } => error.message.clone(),
            other => other.to_string(),
        }),
    }
}

/// A chat rename came back: a failure keeps the old title and says why.
pub fn rename_finished(result: Result<(), String>) {
    if let Err(cause) = result {
        crate::screens::toasts::push(tr(RENAME_FAILED), &cause);
    }
}

// --------------------------------------------------------------- the mount

/// `OCTOSCODE_SCREEN` names -> the board-2 card that renders it. Screens 1-5
/// are `phase4n2-01..05`; 6-12 are the settings cards (`screens::settings`).
/// These Stage B cards are the design record; the product sidebar is the
/// native chrome (`crate::chrome`), which needs no env to be reached.
pub fn card_for(which: &str) -> Option<&'static str> {
    Some(match which {
        "sidebar_grouped" => "phase4n2-01",
        "sidebar_statuses" => "phase4n2-02",
        "sidebar_search" => "phase4n2-03",
        "sidebar_collapsed" => "phase4n2-04",
        "sidebar_drawer" => "phase4n2-05",
        _ => return None,
    })
}

/// Where the board-2 cards live. `OCTOSCODE_CARDS_DIR` overrides (the
/// `lower_probe` convention); the default is the repo's design tree, the same
/// resolution `palette::screen_cards_dir` uses.
pub fn cards_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(
        std::env::var("OCTOSCODE_CARDS_DIR")
            .unwrap_or_else(|_| crate::design::dir("stage-b/phase4-new2/cards").to_string_lossy().to_string()),
    )
}

/// Lower one board-2 card to the host DSL, wiring its CLICK controls through
/// the shared helper so a card tap reaches this module's [`resolve`].
pub fn lower(which: &str) -> Result<String, String> {
    let card = card_for(which).ok_or_else(|| format!("octoscode: unknown sidebar screen {which:?}"))?;
    let dir = cards_dir().join(card);
    let card_text = std::fs::read_to_string(dir.join("page.card"))
        .map_err(|e| format!("octoscode: {card}/page.card: {e}"))?;
    let data_text =
        std::fs::read_to_string(dir.join("page.data.json")).unwrap_or_else(|_| "{}".into());
    let data: Value = serde_json::from_str(&data_text)
        .map_err(|e| format!("octoscode: {card}/page.data.json: {e}"))?;
    let prepared = octoscript_makepad::l0::prepare(&card_text, &data, &dir.join("kit"))?;
    // The DESIGN branch, the artifact Gate B rendered (each card dir ships
    // `page.design.splash`); these five are FIXED chrome, so measured
    // coordinates are inside the RULES 8.10 carve-out.
    let dsl = crate::design::with_fonts(octoscript_makepad::design::to_makepad_ui(&prepared.tree))?;
    Ok(crate::screens::taps::wire_card_events_dir(&dsl, &dir))
}

/// Mount one board-2 card into a splash slot (the `palette::mount_screen`
/// shape), publishing its taps so the `Event::Actions` loop routes them.
pub fn mount(
    cache: &mut crate::mount::MountCache,
    cx: &mut crate::makepad_widgets::Cx,
    splash: crate::makepad_widgets::SplashRef,
    which: &str,
) -> Result<bool, String> {
    let dsl = lower(which)?;
    cache.mount(cx, &splash, &dsl)
}

#[cfg(test)]
mod tests {
    use super::*;
    use octoscode_store::Session;
    use std::sync::Arc;

    const NOW: u64 = 1_790_000_000_000;

    fn session(id: &str, title: &str, ago_min: u64) -> Session {
        Session {
            id: id.into(),
            title: Some(title.into()),
            message_count: 1,
            updated_at: Some(iso(NOW - ago_min * 60_000)),
            last_prompt: None,
            active_turn: false,
        }
    }

    fn iso(ms: u64) -> String {
        let secs = (ms / 1000) as i64;
        let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
        let rem = secs.rem_euclid(86_400);
        format!(
            "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
            rem / 3600,
            (rem % 3600) / 60,
            rem % 60
        )
    }

    /// The board-2 fixture: two workspaces, five threads.
    fn board_store() -> Arc<Store> {
        let store = Arc::new(Store::new());
        store.set_sessions(vec![
            session("s1", "Fix steer queue drop on reconnect", 2),
            session("s2", "Add session fork", 60),
            session("s3", "Review PR #2566", 26 * 60),
            session("s4", "Bump octos-core to a6ea8505", 120),
            session("s5", "Why is hydrate slow?", 27 * 60),
        ]);
        for id in ["s1", "s2", "s3"] {
            store.domains.session.set_workspace_root(id, "/home/user/src/octos");
        }
        for id in ["s4", "s5"] {
            store.domains.session.set_workspace_root(id, "/home/user/src/octoscode-app");
        }
        store.set_active(Some("s1".into()));
        store
    }

    fn rows_text(p: &Projection) -> Vec<String> {
        p.rows
            .iter()
            .map(|r| match r {
                Row::Group { label, count, expanded, .. } => {
                    format!("[{}{label} {count}]", if *expanded { "v " } else { "> " })
                }
                Row::Session { title, time, status, .. } => format!("{title} | {time} | {status:?}"),
                Row::Note(t) => format!("note: {t}"),
                Row::ClearSearch => "clear".into(),
                Row::Divider => "---".into(),
            })
            .collect()
    }

    // -- the one-owner table is the load-bearing contract ---------------------

    #[test]
    fn every_card_event_has_exactly_one_owner_here() {
        // The 13 ids the five board-2 cards declare, plus the three native
        // chrome additions. Nothing may reach the conversation router un-owned.
        const CARD_EVENTS: &[&str] = &[
            "new_chat",
            "session.open",
            "workspace.toggle",
            "workspace.add",
            "workspace.rename",
            "workspace.remove",
            "workspace.menu",
            "workspace.new_chat_here",
            "sidebar.mode.grouped",
            "sidebar.mode.flat",
            "search.focus",
            "search.clear",
            "drawer.close",
        ];
        for id in CARD_EVENTS {
            assert!(is_action(id), "{id} must be owned by screens::sidebar");
        }
        const CHROME: &[&str] = &[
            "drawer.open",
            "sidebar.sort",
            "workspace.rename.cancel",
            "sidebar.collapse",
            "sidebar.expand",
            "search.open",
            "session.delete",
            "session.delete.cancel",
            "session.delete.confirm",
            "session.menu",
            "session.rename",
            "session.rename.cancel",
        ];
        for id in CHROME {
            assert!(is_action(id), "{id} (native chrome) must be owned here");
        }
        assert_eq!(ACTIONS.len(), CARD_EVENTS.len() + CHROME.len(), "no undeclared owners");
    }

    #[test]
    fn a_foreign_id_is_unhandled_not_silently_applied() {
        let _g = crate::screens::theme::test_lock();
        reset_state();
        let ctx = test_ctx();
        assert!(resolve("thread.open", 0, &ctx).is_unhandled());
        assert!(resolve("composer.submit", 0, &ctx).is_unhandled());
    }

    // -- the projection: board screens 1-4 --------------------------------

    #[test]
    fn grouped_mode_projects_the_board_1_tree() {
        let store = board_store();
        let ui = SidebarUi::default();
        let p = project_with(&store, &ui, NOW, &[]);
        assert_eq!(
            rows_text(&p),
            vec![
                "[v octos 3]",
                "Fix steer queue drop on reconnect | 2m | Idle",
                "Add session fork | 1h | Idle",
                "Review PR #2566 | 1d | Idle",
                "[v octoscode-app 2]",
                "Bump octos-core to a6ea8505 | 2h | Idle",
                "Why is hydrate slow? | 1d | Idle",
            ]
        );
        // The active session's row is the selected one.
        assert!(matches!(&p.rows[1], Row::Session { selected: true, store_index: 0, .. }));
    }

    #[test]
    fn flat_mode_lists_every_session_newest_first() {
        let store = board_store();
        let ui = SidebarUi { mode: Mode::Flat, ..Default::default() };
        let p = project_with(&store, &ui, NOW, &[]);
        let titles: Vec<String> = rows_text(&p);
        assert_eq!(titles.len(), 5);
        assert!(titles[0].starts_with("Fix steer queue"));
        assert!(titles[4].starts_with("Why is hydrate slow?"));
        // Oldest flips the order; Fixed keeps the server's (store) order.
        let ui = SidebarUi { mode: Mode::Flat, sort: Sort::Oldest, ..Default::default() };
        let p = project_with(&store, &ui, NOW, &[]);
        assert!(rows_text(&p)[0].starts_with("Why is hydrate slow?"));
        let ui = SidebarUi { mode: Mode::Flat, sort: Sort::Fixed, ..Default::default() };
        let p = project_with(&store, &ui, NOW, &[]);
        let fixed: Vec<String> = rows_text(&p).iter().map(|r| r.split(" |").next().unwrap().to_owned()).collect();
        assert_eq!(fixed[2], "Review PR #2566", "store order, not recency");
    }

    /// A22 row 236 — `background-session-status.test.ts`, case for case, on
    /// a background RECORD of the store (its own queue, interactions and
    /// terminal record).
    #[test]
    fn background_records_follow_background_session_state() {
        use octoscode_store::domains::approval::PendingQuestion;
        use octoscode_store::domains::composer::PromptTurn;
        use octoscode_store::timeline::EntryKind;
        let store = Store::new();
        for id in ["fg", "never", "noise", "latest", "latest2", "stopped", "limited", "only-stopped", "ledger", "ledger2", "queued"] {
            store.domains.session.note_record(id);
        }
        store.set_active(Some("fg".into()));
        let st = |id: &str| row_status(&store, id, Some("fg"));
        // "keeps a never-run confirmed Session idle"
        assert_eq!(st("never"), Status::Idle);
        // "does not infer completion or failure from metadata, messages,
        // tools or warnings"
        let tl = &store.domains.session.timeline;
        tl.append("noise", Some("t-msg".into()), EntryKind::ASSISTANT_TEXT, "hydrated answer".into());
        tl.append_data("noise", Some("t-tool".into()), EntryKind::TOOL_CALL, "read_file".into(), serde_json::json!({"status": "complete"}));
        tl.upsert_notice("noise", Some("t-warn".into()), "warning:1", "Warning", "something failed", "error");
        tl.upsert_notice("noise", Some("t-x".into()), "terminal:", "Event", "", "info");
        assert_eq!(st("noise"), Status::Idle);
        // "uses the latest real terminal, regardless of later generic activity"
        store.domains.turn.note_session_terminal("latest", "one", "completed");
        assert_eq!(st("latest"), Status::Done);
        store.domains.turn.note_session_terminal("latest", "two", "errored");
        assert_eq!(st("latest"), Status::Failed);
        store.domains.turn.note_session_terminal("latest2", "two", "errored");
        store.domains.turn.note_session_terminal("latest2", "one", "completed");
        tl.upsert_notice("latest2", Some("two".into()), "warning:later", "Warning", "later", "error");
        assert_eq!(st("latest2"), Status::Done);
        // Only REAL terminals count: an interrupted or rate-limited turn's
        // terminal is `info` (timeline/model.ts `settleTimelineTurn`), which
        // `backgroundSessionState` passes over for the one before it.
        store.domains.turn.note_session_terminal("stopped", "one", "completed");
        store.domains.turn.note_session_terminal("stopped", "two", "interrupted");
        assert_eq!(st("stopped"), Status::Done, "a stopped turn is passed over");
        store.domains.turn.note_session_terminal("limited", "one", "errored");
        store.domains.turn.note_session_terminal("limited", "two", "rate_limited");
        assert_eq!(st("limited"), Status::Failed, "a rate-limited turn is passed over");
        store.domains.turn.note_session_terminal("only-stopped", "one", "interrupted");
        assert_eq!(st("only-stopped"), Status::Idle, "no real terminal");
        // (the SELECTED row keeps the web's own rule: its latest terminal,
        // a stop reading 'Stopped' on the failed dot — SessionSidebar.tsx:86-97)
        assert_eq!(row_status(&store, "stopped", Some("stopped")), Status::Failed);
        // "prioritizes the interaction ledger even without a local queue head"
        let question = |s: &str| PendingQuestion {
            question_id: format!("q-{s}"),
            session_id: s.into(),
            turn_id: "t".into(),
            title: "Which branch?".into(),
            body: String::new(),
            questions: serde_json::Value::Null,
            topic: None,
            generation: 0,
            unread: false,
            seq: 0,
        };
        store.domains.approval.set_question(question("ledger"));
        assert_eq!(st("ledger"), Status::Waiting);
        store.domains.composer.submit("ledger2", PromptTurn::local("next", "Continue"));
        store.domains.turn.note_session_terminal("ledger2", "old", "completed");
        store.domains.approval.set_question(question("ledger2"));
        assert_eq!(st("ledger2"), Status::Waiting);
        // "prioritizes current queued work over retained past terminal evidence"
        store.domains.composer.submit("queued", PromptTurn::local("next", "Continue"));
        store.domains.turn.note_session_terminal("queued", "old", "errored");
        assert_eq!(st("queued"), Status::Running);
        store.domains.composer.submit("queued", PromptTurn::local("later", "And then"));
        let snap = background_snapshot(&store, "queued");
        assert_eq!((snap.active_turn_id.as_deref(), snap.queued_count), (Some("next"), 1));
        // The selected Session is never "background".
        assert!(!background_sessions(&store).iter().any(|b| b.session_id == "fg"));
        assert_eq!(status_label(Status::Running, true), "Working in background");
        assert_eq!(status_label(Status::Failed, true), "Background turn failed");
    }

    #[test]
    fn statuses_follow_the_web_precedence() {
        use octoscode_store::domains::approval::PendingQuestion;
        use octoscode_store::timeline::EntryKind;
        let store = board_store();
        // running: the listed active_turn flag
        let mut list = store.sessions();
        list[0].active_turn = true;
        store.set_sessions(list);
        // waiting: an outstanding user question for s2
        store.domains.approval.set_question(PendingQuestion {
            question_id: "q1".into(),
            session_id: "s2".into(),
            turn_id: "t2".into(),
            title: "Which branch?".into(),
            body: String::new(),
            questions: serde_json::Value::Null,
            ..Default::default()
        });
        // done / failed: the newest terminal turn of the session's timeline
        let tl = &store.domains.session.timeline;
        tl.append("s3", Some("t3".into()), EntryKind::ASSISTANT_TEXT, "ok".into());
        store.domains.turn.set_terminal("t3", "completed");
        tl.append("s4", Some("t4a".into()), EntryKind::ASSISTANT_TEXT, "a".into());
        store.domains.turn.set_terminal("t4a", "completed");
        tl.append("s4", Some("t4b".into()), EntryKind::ASSISTANT_TEXT, "b".into());
        store.domains.turn.set_terminal("t4b", "errored");
        let active = store.active_session();
        let st = |id: &str| session_status(&store, id, active.as_deref());
        assert_eq!(st("s1"), Status::Running);
        assert_eq!(st("s2"), Status::Waiting);
        assert_eq!(st("s3"), Status::Done);
        assert_eq!(st("s4"), Status::Failed, "the NEWEST terminal decides");
        assert_eq!(st("s5"), Status::Idle);
        // An interrupted newest turn is a failed outcome ("Stopped").
        tl.append("s3", Some("t3b".into()), EntryKind::ASSISTANT_TEXT, "x".into());
        store.domains.turn.set_terminal("t3b", "interrupted");
        assert_eq!(st("s3"), Status::Failed);
    }

    #[test]
    fn search_is_fail_closed_and_names_the_empty_group() {
        let store = board_store();
        let ui = SidebarUi { query: "hydrate".into(), ..Default::default() };
        let p = project_with(&store, &ui, NOW, &[]);
        assert_eq!(
            rows_text(&p),
            vec![
                "[v octos 3]",
                "note: No chats in octos match \u{201c}hydrate\u{201d}",
                "---",
                "[v octoscode-app 2]",
                "Why is hydrate slow? | 1d | Idle",
                "clear",
            ]
        );
        // The hit carries the highlight's char range.
        let hit = p.rows.iter().find_map(|r| match r {
            Row::Session { matched, title, .. } => Some((title.clone(), *matched)),
            _ => None,
        });
        let (title, m) = hit.expect("one hit");
        assert_eq!(split_chars(&title, m.unwrap()).1, "hydrate");
        // A query that matches nothing yields NOTHING, never the full list.
        let ui = SidebarUi { query: "zzz".into(), mode: Mode::Flat, ..Default::default() };
        let p = project_with(&store, &ui, NOW, &[]);
        assert_eq!(rows_text(&p), vec!["note: No chats match \u{201c}zzz\u{201d}", "clear"]);
    }

    #[test]
    fn search_is_case_insensitive_and_cjk_safe() {
        assert_eq!(find_ci("Why is HYDRATE slow?", "hydrate"), Some((7, 14)));
        assert_eq!(find_ci("修复 重连 队列", "重连"), Some((3, 5)));
        assert_eq!(split_chars("修复 重连 队列", (3, 5)).1, "重连");
        assert_eq!(find_ci("abc", ""), None);
    }

    #[test]
    fn a_collapsed_group_keeps_its_count_and_hides_its_rows() {
        let _g = crate::screens::theme::test_lock();
        reset_state();
        let store = board_store();
        let ctx_store = store.clone();
        let p = project_recorded(&ctx_store, NOW, &[]);
        assert_eq!(p.groups.len(), 2);
        let ctx = ctx_for(&store);
        resolve("workspace.toggle", 0, &ctx);
        let p = project_recorded(&store, NOW, &[]);
        assert_eq!(rows_text(&p)[0], "[> octos 3]");
        assert_eq!(rows_text(&p)[1], "[v octoscode-app 2]");
        // Toggle again restores it.
        resolve("workspace.toggle", 0, &ctx);
        let p = project_recorded(&store, NOW, &[]);
        assert_eq!(rows_text(&p)[0], "[v octos 3]");
    }

    #[test]
    fn the_overflow_menu_rename_and_remove_address_the_projected_group() {
        let _g = crate::screens::theme::test_lock();
        reset_state();
        let store = board_store();
        let ctx = ctx_for(&store);
        project_recorded(&store, NOW, &[]);
        resolve("workspace.menu", 1, &ctx);
        assert_eq!(menu_for().map(|m| m.0), Some(1));
        resolve("workspace.menu", 1, &ctx);
        assert_eq!(menu_for(), None, "a second click closes it");
        // Rename: start, commit, and the label changes.
        resolve("workspace.rename", 1, &ctx);
        assert!(renaming().is_some());
        rename_commit("app");
        let p = project_recorded(&store, NOW, &[]);
        assert_eq!(p.groups[1].label, "app");
        // Remove hides the group AND its sessions.
        resolve("workspace.remove", 1, &ctx);
        let p = project_recorded(&store, NOW, &[]);
        assert_eq!(p.groups.len(), 1);
        assert!(!rows_text(&p).iter().any(|r| r.contains("hydrate")));
    }

    #[test]
    fn new_chat_here_carries_the_workspace_path() {
        let _g = crate::screens::theme::test_lock();
        reset_state();
        let store = board_store();
        let ctx = ctx_for(&store);
        project_recorded(&store, NOW, &[]);
        assert_eq!(
            resolve("workspace.new_chat_here", 1, &ctx),
            Effect::NewChatInWorkspace {
                workspace: "octoscode-app".into(),
                path: Some("/home/user/src/octoscode-app".into()),
            }
        );
        // A stale index is Unhandled, never a panic or a wrong workspace.
        assert!(resolve("workspace.new_chat_here", 9, &ctx).is_unhandled());
    }

    #[test]
    fn session_open_routes_with_the_store_index_and_closes_the_drawer() {
        let _g = crate::screens::theme::test_lock();
        reset_state();
        set_drawer_open(true);
        let store = board_store();
        let ctx = ctx_for(&store);
        assert_eq!(resolve("session.open", 3, &ctx), Effect::OpenSession { index: 3 });
        assert!(!drawer_open(), "selecting from the drawer dismisses it");
    }

    /// The delete control of the row titled `title` in the last projection.
    fn delete_of(store: &Store, title: &str) -> RowDelete {
        project_recorded(store, NOW, &[])
            .rows
            .iter()
            .find_map(|r| match r {
                Row::Session { title: t, delete, .. } if t == title => Some(*delete),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no row {title:?}"))
    }

    /// #18 — Session history's A8 rules on the sidebar's chat rows: only
    /// when `session/delete` is advertised, never the open chat, an explicit
    /// confirmation first, one delete at a time.
    #[test]
    fn a_chat_row_asks_before_it_deletes_and_never_the_open_chat() {
        let _g = crate::screens::theme::test_lock();
        reset_state();
        let store = board_store();
        let ctx = ctx_for(&store);
        // Unadvertised: no control, and the id does nothing.
        assert_eq!(delete_of(&store, "Add session fork"), RowDelete::None);
        assert_eq!(resolve("session.delete", 1, &ctx), Effect::Applied);
        assert_eq!(snapshot().confirm_delete, None);
        store.domains.config.set_supported_methods(vec!["session/delete".into()]);
        // The open chat (s1, store index 0) is never offered.
        assert_eq!(delete_of(&store, "Fix steer queue drop on reconnect"), RowDelete::None);
        assert_eq!(delete_of(&store, "Add session fork"), RowDelete::Offered);
        resolve("session.delete", 0, &ctx);
        assert_eq!(snapshot().confirm_delete, None, "the open chat is never asked about");
        // The × asks first; Cancel keeps the chat.
        resolve("session.delete", 1, &ctx);
        assert_eq!(snapshot().confirm_delete.as_deref(), Some("s2"));
        assert_eq!(delete_of(&store, "Add session fork"), RowDelete::Confirming);
        resolve("session.delete.cancel", 1, &ctx);
        assert_eq!(delete_of(&store, "Add session fork"), RowDelete::Offered);
        // Confirm hands the caller the one delete.
        resolve("session.delete", 1, &ctx);
        assert_eq!(resolve("session.delete.confirm", 1, &ctx), Effect::DeleteSession { id: "s2".into() });
        assert_eq!(delete_of(&store, "Add session fork"), RowDelete::Deleting);
        // Single-flight: another row shows no × and cannot ask while it
        // runs, and a stale confirm does nothing.
        assert_eq!(delete_of(&store, "Review PR #2566"), RowDelete::None);
        resolve("session.delete", 2, &ctx);
        assert_eq!(snapshot().confirm_delete, None);
        assert_eq!(resolve("session.delete.confirm", 2, &ctx), Effect::Applied);
        // A stale index is Unhandled, never a panic or a wrong chat.
        assert!(resolve("session.delete", 9, &ctx).is_unhandled());
        // Session history waits for it too.
        let mut switch = crate::screens::board3::switcher::SwitchState::default();
        crate::screens::board3::switcher::perform(&mut switch, "b3.switch.delete", 2, &store);
        assert_eq!(switch.confirm_delete, None, "one delete at a time across both surfaces");
        reset_state();
    }

    #[test]
    fn a_confirmation_never_outlives_the_chat_becoming_open() {
        let _g = crate::screens::theme::test_lock();
        reset_state();
        let store = board_store();
        store.domains.config.set_supported_methods(vec!["session/delete".into()]);
        let ctx = ctx_for(&store);
        resolve("session.delete", 1, &ctx);
        // Opening a row dismisses the confirmation.
        resolve("session.open", 1, &ctx);
        assert_eq!(snapshot().confirm_delete, None);
        // A chat that became the open one while asked about is not deleted.
        resolve("session.delete", 1, &ctx);
        store.set_active(Some("s2".into()));
        assert_eq!(delete_of(&store, "Add session fork"), RowDelete::None);
        assert_eq!(resolve("session.delete.confirm", 1, &ctx), Effect::Applied);
        assert_eq!(snapshot().deleting, None);
    }

    /// #18 — a failure keeps the row and says why (a toast: the plain lead,
    /// the server's message as its cause); success leaves no row behind.
    #[test]
    fn a_failed_delete_keeps_the_row_and_says_why() {
        let _g = crate::screens::theme::test_lock();
        reset_state();
        crate::screens::toasts::reset();
        let store = board_store();
        store.domains.config.set_supported_methods(vec!["session/delete".into()]);
        let ctx = ctx_for(&store);
        resolve("session.delete", 1, &ctx);
        resolve("session.delete.confirm", 1, &ctx);
        delete_finished("s2", Err("session is busy".into()));
        assert_eq!(snapshot().deleting, None);
        assert_eq!(delete_of(&store, "Add session fork"), RowDelete::Offered, "the row stays");
        let (toasts, _) = crate::screens::toasts::snapshot();
        assert_eq!(toasts.len(), 1);
        assert_eq!((toasts[0].lead.as_str(), toasts[0].cause.as_str()), (DELETE_FAILED, "session is busy"));
        // Success: the delete took the chat out of the store; nothing is said.
        resolve("session.delete", 1, &ctx);
        resolve("session.delete.confirm", 1, &ctx);
        store.domains.session.forget("s2");
        delete_finished("s2", Ok(()));
        assert_eq!(snapshot().deleting, None);
        let p = project_recorded(&store, NOW, &[]);
        assert!(!rows_text(&p).iter().any(|r| r.starts_with("Add session fork")));
        assert_eq!(crate::screens::toasts::snapshot().0.len(), 1);
        crate::screens::toasts::reset();
    }

    /// Whether the row titled `title` is a rename field in the last projection.
    fn renaming_row(store: &Store, title: &str) -> bool {
        project_recorded(store, NOW, &[])
            .rows
            .iter()
            .any(|r| matches!(r, Row::Session { title: t, renaming: true, .. } if t == title))
    }

    /// A chat row's context menu opens only when it offers something:
    /// Rename when `session/title.set` is advertised (the open chat too),
    /// Delete only where #18 offers the row's ×.
    #[test]
    fn a_chat_menu_offers_rename_when_advertised_and_delete_where_the_row_does() {
        let _g = crate::screens::theme::test_lock();
        reset_state();
        let store = board_store();
        let ctx = ctx_for(&store);
        // Nothing advertised: a right-click opens nothing.
        assert_eq!(resolve("session.menu", 1, &ctx), Effect::Applied);
        assert_eq!(chat_menu(&store), None);
        // Delete only: not on the open chat (s1, index 0).
        store.domains.config.set_supported_methods(vec!["session/delete".into()]);
        resolve("session.menu", 0, &ctx);
        assert_eq!(chat_menu(&store), None, "the open chat offers no delete");
        resolve("session.menu", 1, &ctx);
        assert_eq!(chat_menu(&store), Some(ChatMenu { index: 1, rename: false, delete: true }));
        // The same row keeps it open; another row moves it.
        resolve("session.menu", 1, &ctx);
        assert_eq!(chat_menu(&store), Some(ChatMenu { index: 1, rename: false, delete: true }));
        // A right-click on a row that offers nothing closes it.
        resolve("session.menu", 0, &ctx);
        assert_eq!(chat_menu(&store), None);
        store.domains.config.set_supported_methods(vec!["session/delete".into(), "session/title.set".into()]);
        resolve("session.menu", 0, &ctx);
        assert_eq!(chat_menu(&store), Some(ChatMenu { index: 0, rename: true, delete: false }), "the open chat renames");
        resolve("session.menu", 2, &ctx);
        assert_eq!(chat_menu(&store), Some(ChatMenu { index: 2, rename: true, delete: true }));
        // Its Delete is #18's own confirmation, in the row.
        resolve("session.delete", 2, &ctx);
        assert_eq!(chat_menu(&store), None);
        assert_eq!(delete_of(&store, "Review PR #2566"), RowDelete::Confirming);
        // A click outside closes it.
        resolve("session.menu", 3, &ctx);
        close_menu();
        assert_eq!(chat_menu(&store), None);
        // The chat whose delete is in flight is never renamed.
        resolve("session.delete.confirm", 2, &ctx);
        resolve("session.rename", 2, &ctx);
        assert_eq!(renaming_chat(), None);
        // A menu that stops offering anything closes (never held undrawn).
        resolve("session.menu", 3, &ctx);
        assert!(chat_menu(&store).is_some());
        store.domains.config.set_supported_methods(vec![]);
        assert_eq!(chat_menu(&store), None);
        assert_eq!(snapshot().chat_menu, None);
        // A stale index is Unhandled, never a panic or a wrong chat.
        assert!(resolve("session.menu", 9, &ctx).is_unhandled());
        assert!(resolve("session.rename", 9, &ctx).is_unhandled());
    }

    /// Rename turns the row's title into a field seeded with the chat's
    /// title; Return sends a changed name, a blank or unchanged one sends
    /// nothing, and Cancel keeps the title.
    #[test]
    fn a_chat_rename_commits_a_changed_name_and_keeps_the_title_otherwise() {
        let _g = crate::screens::theme::test_lock();
        reset_state();
        let store = board_store();
        let ctx = ctx_for(&store);
        // Unadvertised: the id does nothing.
        resolve("session.rename", 1, &ctx);
        assert_eq!(renaming_chat(), None);
        store.domains.config.set_supported_methods(vec!["session/title.set".into()]);
        resolve("session.menu", 1, &ctx);
        resolve("session.rename", 1, &ctx);
        assert_eq!(chat_menu(&store), None, "Rename closes the menu");
        assert_eq!(renaming_chat().as_deref(), Some("s2"));
        assert!(renaming_row(&store, "Add session fork"));
        assert_eq!(snapshot().chat_title, "Add session fork", "seeded with its title");
        assert!(take_focus_chat_title(), "the field takes the keys once");
        assert!(!take_focus_chat_title());
        // Return with a changed name: the id and the trimmed title to send.
        set_chat_title("  Fork a session ");
        assert_eq!(snapshot().chat_title, "  Fork a session ");
        assert_eq!(rename_chat_commit(&store, "  Fork a session "), Some(("s2".into(), "Fork a session".into())));
        assert_eq!(renaming_chat(), None);
        assert!(!renaming_row(&store, "Add session fork"));
        // Blank or unchanged: nothing to send, the title stays.
        resolve("session.rename", 1, &ctx);
        assert_eq!(rename_chat_commit(&store, "   "), None);
        resolve("session.rename", 1, &ctx);
        assert_eq!(rename_chat_commit(&store, "Add session fork"), None);
        // Escape / a click elsewhere cancels; a stale commit sends nothing.
        resolve("session.rename", 1, &ctx);
        resolve("session.rename.cancel", 1, &ctx);
        assert_eq!(renaming_chat(), None);
        assert_eq!(rename_chat_commit(&store, "Late"), None);
        set_chat_title("ignored");
        assert_eq!(snapshot().chat_title, "", "no field, no text");
        // The open chat renames too; an untitled chat starts empty.
        resolve("session.rename", 0, &ctx);
        assert_eq!(renaming_chat().as_deref(), Some("s1"));
        let mut list = store.sessions();
        list[4].title = None;
        store.set_sessions(list);
        resolve("session.rename", 4, &ctx);
        assert_eq!(snapshot().chat_title, "", "never \"New chat\"");
        assert_eq!(renaming_chat().as_deref(), Some("s5"));
        // Closing the drawer abandons it.
        resolve("drawer.close", 0, &ctx);
        assert_eq!(renaming_chat(), None);
        // A chat that leaves the list takes its rename with it.
        resolve("session.rename", 2, &ctx);
        assert_eq!(live_rename(&store).as_deref(), Some("s3"));
        store.domains.session.forget("s3");
        assert_eq!(live_rename(&store), None);
        assert_eq!(renaming_chat(), None);
    }

    /// A rename that comes back renamed reads the new title in the row; a
    /// failure keeps the old one and says why (the server's message).
    #[test]
    fn a_failed_rename_keeps_the_title_and_says_why() {
        let _g = crate::screens::theme::test_lock();
        reset_state();
        crate::screens::toasts::reset();
        let store = board_store();
        rename_finished(Err("title too long".into()));
        let (toasts, _) = crate::screens::toasts::snapshot();
        assert_eq!(toasts.len(), 1);
        assert_eq!((toasts[0].lead.as_str(), toasts[0].cause.as_str()), (RENAME_FAILED, "title too long"));
        assert!(rows_text(&project_recorded(&store, NOW, &[])).iter().any(|r| r.starts_with("Add session fork |")));
        // Success: the store's title is what every surface reads.
        assert!(store.domains.session.set_title("s2", "Fork a session"));
        rename_finished(Ok(()));
        assert!(rows_text(&project_recorded(&store, NOW, &[])).iter().any(|r| r.starts_with("Fork a session |")));
        assert_eq!(crate::screens::toasts::snapshot().0.len(), 1, "success says nothing");
        crate::screens::toasts::reset();
    }

    #[test]
    fn the_drawer_opens_and_closes_and_takes_the_search_focus_with_it() {
        let _g = crate::screens::theme::test_lock();
        reset_state();
        let store = board_store();
        let ctx = ctx_for(&store);
        resolve("drawer.open", 0, &ctx);
        assert!(drawer_open());
        resolve("search.focus", 0, &ctx);
        resolve("drawer.close", 0, &ctx);
        assert!(!drawer_open());
        assert!(!snapshot().search_focused);
    }

    #[test]
    fn the_rail_collapses_and_its_search_expands_and_focuses() {
        let _g = crate::screens::theme::test_lock();
        reset_state();
        let store = board_store();
        let ctx = ctx_for(&store);
        resolve("sidebar.collapse", 0, &ctx);
        assert!(snapshot().rail);
        resolve("search.open", 0, &ctx);
        let s = snapshot();
        assert!(!s.rail && s.search_focused);
        assert!(take_focus_search(), "the host gets one focus request");
        assert!(!take_focus_search());
        resolve("sidebar.collapse", 0, &ctx);
        resolve("sidebar.expand", 0, &ctx);
        assert!(!snapshot().rail);
    }

    #[test]
    fn clear_restores_every_row() {
        let _g = crate::screens::theme::test_lock();
        reset_state();
        let store = board_store();
        let ctx = ctx_for(&store);
        assert!(set_query("hydrate"));
        assert!(!set_query("hydrate"), "an unchanged query is not a change");
        resolve("search.clear", 0, &ctx);
        assert_eq!(query(), "");
        let p = project_recorded(&store, NOW, &[]);
        assert_eq!(p.rows.iter().filter(|r| matches!(r, Row::Session { .. })).count(), 5);
    }

    #[test]
    fn relative_labels_match_the_web_buckets() {
        assert_eq!(relative_label(NOW - 30_000, NOW), "now");
        assert_eq!(relative_label(NOW - 2 * 60_000, NOW), "2m");
        assert_eq!(relative_label(NOW - 60 * 60_000, NOW), "1h");
        assert_eq!(relative_label(NOW - 26 * 3_600_000, NOW), "1d");
        assert_eq!(relative_label(NOW - 3 * 86_400_000, NOW), "3d");
        assert_eq!(parse_rfc3339_ms("2026-10-01T15:39:00Z"), Some(1_790_869_140_000));
        assert_eq!(
            parse_rfc3339_ms("2026-10-01T17:39:00.250+02:00"),
            Some(1_790_869_140_250)
        );
        assert_eq!(parse_rfc3339_ms("yesterday"), None);
        assert_eq!(short_date(1_790_869_140_000), "Oct 1");
    }

    #[test]
    fn untitled_sessions_read_new_chat_and_unknown_roots_group_as_sessions() {
        let store = Arc::new(Store::new());
        store.set_sessions(vec![Session {
            id: "x".into(),
            title: None,
            message_count: 0,
            updated_at: None,
            last_prompt: Some("  ".into()),
            active_turn: false,
        }]);
        let p = project_with(&store, &SidebarUi::default(), NOW, &[]);
        assert_eq!(rows_text(&p), vec!["[v Sessions 1]", "New chat |  | Idle"]);
    }

    #[test]
    fn remembered_workspaces_show_as_empty_groups() {
        let store = board_store();
        let p = project_with(&store, &SidebarUi::default(), NOW, &["/home/user/src/web".into()]);
        let text = rows_text(&p);
        assert_eq!(text[text.len() - 2], "[v web 0]");
        assert_eq!(text[text.len() - 1], "note: No chats yet.");
    }

    // -- test helpers ---------------------------------------------------------

    fn test_ctx() -> Ctx<'static> {
        let store = Arc::new(Store::new());
        ctx_for(&store)
    }

    fn ctx_for(store: &Arc<Store>) -> Ctx<'static> {
        let ui = Arc::new(Mutex::new(crate::flow::FlowUi::default()));
        Ctx::new(Box::leak(Box::new(store.clone())), Box::leak(Box::new(ui)))
    }
}
