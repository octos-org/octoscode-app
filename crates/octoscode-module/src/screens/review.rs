//! #30a — Stage C wiring for board 3.1 Review panel, 3.2 Code review run
//! (`design/stage-b/autonomy/cards/autonomy-{01,02}`).
//!
//! Same door rule as the other screens (8.8 condition 2): the cards see
//! binding ids and action ids only; this module owns the board-3 review table.
//!
//! * [`query`] — store + the screen cache ([`RevUi`]) → the cards' data slots;
//! * [`resolve`] — an action id → a pure [`Effect`];
//! * [`spawn`] — the effect → `diff/preview/get` / `review/start` over the
//!   production client ([`Conversation::client`]), receipts folded into the
//!   store's review domain and the screen cache.
//!
//! Behaviour citations (docs/parity-matrix.csv, review rows):
//! * authoritative diff preview — `diff/preview/get`
//!   (`DiffReviewDialog.tsx:25`; the +N/−N totals are counted over the
//!   preview's lines, `DiffReviewDialog.tsx:32-42`, header `+{a}`/`−{d}` at
//!   `:79-80`);
//! * LINE marks — `diffKind` collapses the wire's line kinds to
//!   added/removed/context (`diff-presentation.ts:17-23`); the card carries
//!   the +/− marks as its `mk_*` gutter slots. The WORD-level marks, the
//!   syntax colours and their bound live in the diff review dialog (A28:
//!   `board3::diff_words`, `board3::diff_review`);
//! * native review start — `review/start` gated on the method AND the
//!   `review.start.v1` feature (`native-review.ts:18-24`); every withholding
//!   cause is one typed literal (`native-review.ts:33-55`); the dialog
//!   disables Start while blocked and shows the reason as `role=status`
//!   (`NativeReviewDialog.tsx:84-97`); the web sends
//!   `{session_id, turn_id, delivery: "inline"}` (`history.ts:250`).
use std::sync::{Mutex, OnceLock};

use serde_json::{json, Value};

use octoscode_store::domains::review::StartedReview;
use octoscode_store::Store;

use crate::bindings::Ctx;
use crate::flow::Conversation;

/// The declared binding ids (`id`, `description`) — every slot the two cards
/// fill from live state. Authored chrome the wire never carries (title, fold
/// note, findings badges) stays authored and is NOT declared here.
pub const BINDINGS: &[(&str, &str)] = &[
    ("review.scope", "the scope pill label, e.g. \"Last turn ▾\""),
    ("review.add", "\"+62\"-style header additions total"),
    ("review.del", "\"-5\"-style header deletions total"),
    ("review.file1.path", "first changed file's path"),
    ("review.file1.add", "first file's \"+n\""),
    ("review.file1.del", "first file's \"-n\""),
    ("review.file2.path", "second changed file's path"),
    ("review.file2.add", "second file's \"+n\""),
    ("review.file2.del", "second file's \"-n\""),
    ("review.file3.path", "third changed file's path"),
    ("review.file3.add", "third file's \"+n\""),
    ("review.file3.del", "third file's \"-n\""),
    ("review.line0", "first preview line's content"),
    ("review.line1", "second preview line's content"),
    ("review.line2", "third preview line's content"),
    ("review.line3", "fourth preview line's content"),
    ("review.line4", "fifth preview line's content"),
    ("review.line5", "sixth preview line's content"),
    ("review.line6", "seventh preview line's content"),
    ("review.line7", "eighth preview line's content"),
    ("review.num0", "first line's gutter number"),
    ("review.num1", "second line's gutter number"),
    ("review.num2", "third line's gutter number"),
    ("review.num3", "fourth line's gutter number"),
    ("review.num4", "fifth line's gutter number"),
    ("review.num5", "sixth line's gutter number"),
    ("review.num6", "seventh line's gutter number"),
    ("review.num7", "eighth line's gutter number"),
    ("review.mark2", "third line's mark (+/-)"),
    ("review.mark3", "fourth line's mark (+/-)"),
    ("review.mark4", "fifth line's mark (+/-)"),
    ("review.mark5", "sixth line's mark (+/-)"),
    ("review.mark6", "seventh line's mark (+/-)"),
    ("review.status", "code-review run status or typed blocked reason"),
    ("review.start_label", "the start button's label (\"Start native review\")"),
    ("review.file_path", "the diff header: the SELECTED file's path"),
    ("review.fold", "\"⋮ N unmodified lines ⋮\" from the real fold"),
    ("review.finding_high.path", "high finding's path (empty until a review result)"),
    ("review.finding_high.text", "high finding's text (empty until a review result)"),
    ("review.finding_low.path", "low finding's path (empty until a review result)"),
    ("review.finding_low.text", "low finding's text (empty until a review result)"),
    ("review.finding_high.badge", "High badge chrome (empty until a review result)"),
    ("review.finding_low.badge", "Low badge chrome (empty until a review result)"),
];

/// The action ids the cards' `service-actions.json` declare. ONE OWNER: these
/// never reach the conversation router (lib.rs routes them first).
pub const ACTIONS: &[(&str, &str)] = &[
    ("diff.scope", "cycle the diff scope pill (last turn / project)"),
    ("review.start", "start the server's native code review"),
];

pub fn owns_binding(id: &str) -> bool {
    BINDINGS.iter().any(|(b, _)| *b == id)
}

pub fn owns_action(id: &str) -> bool {
    ACTIONS.iter().any(|(a, _)| *a == id)
}

/// lib.rs routes owned action ids before the conversation router.
pub fn is_action(id: &str) -> bool {
    owns_action(id)
}

// ---------------------------------------------------------------- screen state

/// The diff scope the pill shows. The web's dialog reviews either the last
/// confirmed turn or the current project changes
/// (`NativeReviewDialog.tsx:80-82` placeholder, `DiffReviewDialog` title).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    LastTurn,
    Project,
}

impl Scope {
    fn label(&self) -> &'static str {
        match self {
            Scope::LastTurn => "Last turn",
            Scope::Project => "Project",
        }
    }
    fn cycle(&self) -> Self {
        match self {
            Scope::LastTurn => Scope::Project,
            Scope::Project => Scope::LastTurn,
        }
    }
}

/// One flattened preview line for the slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub kind: String,
    pub content: String,
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
}

impl Line {
    /// `diffKind` (`diff-presentation.ts:17-23`): the wire kinds collapse to
    /// added/removed/context; the gutter mark is `+`/`-`/empty.
    pub fn mark(&self) -> &'static str {
        match self.kind.as_str() {
            "added" => "+",
            "removed" => "-",
            _ => "",
        }
    }
    /// The gutter pair the web renders — OLD|NEW columns, empty half when
    /// the line has no number on that side (`DiffReviewDialog.tsx:152` the
    /// "Old line" columnheader, `:195` the `old_line` cell, `:161` the row
    /// key carrying BOTH old_line and new_line). One string here, two
    /// columns there: a removed line keeps its old number ("2|"), the added
    /// replacement takes the new one ("|2") — never a duplicate.
    pub fn gutter(&self) -> String {
        // (old, new) — the match head must agree with the arms' bindings
        // (the original num() matched (new, old), which inverted every arm).
        match (self.old_line, self.new_line) {
            (Some(o), Some(n)) => format!("{o}|{n}"),
            (Some(o), None) => format!("{o}|"),
            (None, Some(n)) => format!("|{n}"),
            _ => String::new(),
        }
    }
}

/// One file's live row values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRow {
    pub path: String,
    pub add: u64,
    pub del: u64,
}

/// The screen cache (the web keeps the same data in component state; the
/// protocol never pushes it). UI-local, like `workspace::WsState`.
#[derive(Debug, Default)]
pub struct RevUi {
    pub scope: Option<Scope>,
    /// The last CONFIRMED turn id the wire announced (`turn/completed`) —
    /// the turn a native review is started FOR (`history.ts:250`).
    pub last_turn_id: Option<String>,
    /// The preview id the wire attached to that turn
    /// (`interaction.ts:99-100` reads it off the turn's diff).
    pub preview_id: Option<String>,
    /// The fetched preview's files (flattened rows + per-file counts).
    pub files: Vec<FileRow>,
    /// The file whose hunks the diff body renders (the first file that
    /// carries a change, else the first) — the header names it.
    pub selected_file: Option<String>,
    /// The selected file's rows, windowed to the card's row slots.
    pub lines: Vec<Line>,
    /// Preview rows not displayed (the real fold count under "⋮ N unmodified
    /// lines ⋮").
    pub hidden: u64,
    /// The accepted `review/start` receipt (agents admitted).
    pub agents: Option<u32>,
    /// The typed reason native review is withheld, when it is.
    pub blocked: Option<&'static str>,
    /// A10 — the dialog's "Review instructions (optional)" text, read from
    /// its field when Start is pressed (rendered inert: plain text, sent as
    /// typed, trimmed; never fabricated).
    pub prompt: String,
    /// A10 — the accepted review's own turn id (its terminal frees the
    /// dialog for a new review).
    pub review_turn: Option<String>,
}

/// A10 — the instructions field's text at the moment Start is pressed.
pub fn set_prompt(text: &str) {
    state().prompt = text.to_owned();
}

fn state() -> MutexGuard<'static, RevUi> {
    static STATE: OnceLock<Mutex<RevUi>> = OnceLock::new();
    // Poison-tolerant: the cache is plain data; a panicking holder (a test
    // assert) must not cascade PoisonError through every later query.
    STATE
        .get_or_init(|| Mutex::new(RevUi::default()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// Test/probe access to the screen cache (a separate binary sees only the
/// crate's public API). Sets the full scenario BEFORE the query/resolve.
pub fn ui() -> MutexGuard<'static, RevUi> {
    state()
}

/// Serialise whole set+act+assert scenarios in tests (query/resolve take the
/// STATE lock internally; this lock is a different mutex, so no cycle).
#[doc(hidden)]
pub fn test_lock() -> MutexGuard<'static, ()> {
    static SEQ: OnceLock<Mutex<()>> = OnceLock::new();
    // Poison-tolerant: one test's assert failure must not fail the rest.
    SEQ
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// Clear the screen cache (tests start from a known state).
pub fn reset() {
    *state() = RevUi::default();
}
use std::sync::MutexGuard;

/// Record the wire's confirmations. The ONLY turn-terminal path the real
/// server sends is the projection envelope (`payload.type ==
/// "turn_terminal"`, 28 frames across the committed fixtures; live-gate seq
/// 156 carries `turn_id` + `data.outcome:"completed"` top-level) — no
/// fixture ever carries a `turn/completed` METHOD frame, so listening on one
/// wired the screen to a path production never takes (LESSONS 5).
pub fn note_transport_event(evt: &octos_app_transport::TransportEvent) {
    use octos_app_transport::TransportEvent;
    let payload = match evt {
        TransportEvent::DurableNotification { payload, .. }
        | TransportEvent::EphemeralNotification { payload } => payload,
        _ => return,
    };
    if payload.method() != "projection/envelope" {
        return;
    }
    note_envelope(&octoscode_client::trace::wire_params(payload));
}

/// Fold one projection-envelope body: a COMPLETED `turn_terminal` confirms
/// the turn a native review reviews (`history.ts:250`). The preview id, when
/// the server attaches one, rides the same record (the web reads it off the
/// turn's diff, `interaction.ts:99-100`); the committed fixtures carry none,
/// so the slot honestly stays None (the authored copy renders) until a real
/// preview arrives.
pub fn note_envelope(body: &Value) {
    // A10 — the accepted review's own turn ending (any outcome) frees the
    // review: the dialog offers a new start.
    if body["payload"]["type"] == "turn_terminal" {
        let mut st = state();
        if st.review_turn.is_some() && body["turn_id"].as_str() == st.review_turn.as_deref() {
            st.review_turn = None;
            st.agents = None;
        }
    }
    if body["payload"]["type"] != "turn_terminal"
        || body["payload"]["data"]["outcome"] != "completed"
    {
        return;
    }
    let turn = body["turn_id"].as_str().map(str::to_owned);
    let preview = body["payload"]["data"]["diff"]["preview_id"]
        .as_str()
        .or_else(|| body["diff"]["preview_id"].as_str())
        .map(str::to_owned);
    let mut st = state();
    if let Some(t) = turn {
        st.last_turn_id = Some(t);
    }
    if let Some(p) = preview {
        st.preview_id = Some(p);
    }
}

/// #P4f2 row 7: adopt a preview id announced by an APPROVAL payload, not by a
/// `turn_terminal` projection.
///
/// The web binds `D` on the showing approval and calls
/// `onReviewDiff(previewId)` with the id read off that card
/// (`ApprovalPanel.tsx:45`, `approvalDiffPreviewId` —
/// `packages/client/src/interaction.ts:94-102`). Natively the shell hands the
/// id here, and [`Effect::ScopeCycle`]'s existing `diff/preview/get` call
/// fetches it — no second fetch path, and the card's rows render from the same
/// [`fold_preview`].
pub fn set_preview_id(preview_id: String) {
    state().preview_id = Some(preview_id);
}

// ------------------------------------------------------------------- bindings

/// Per-file +/− counts over the file's hunk lines
/// (`DiffReviewDialog.tsx:34-41` counts the same way per file).
fn file_counts(file: &Value) -> (u64, u64) {
    let mut add = 0u64;
    let mut del = 0u64;
    for hunk in file["hunks"].as_array().unwrap_or(&Vec::new()) {
        for line in hunk["lines"].as_array().unwrap_or(&Vec::new()) {
            match line["kind"].as_str() {
                Some("added") => add += 1,
                Some("removed") => del += 1,
                _ => {}
            }
        }
    }
    (add, del)
}

/// The typed withholding reason, precedence per `native-review.ts:33-55`.
/// (`authorityChanged` needs RPC-authority identity the store does not keep —
/// not detectable here; the other four are.)
pub fn blocked_reason(store: &Store, ui: &crate::flow::FlowUi) -> Option<&'static str> {
    // A5: the METHOD half reads the negotiated method list (where the
    // transport puts methods — `config.supported_methods`, the #P4e1b F1
    // finding); the capability list carries only feature names, so reading the
    // method there withheld review from every real server.
    let method_ok = crate::screens::dialog::advertises(store, "review/start");
    let feature_ok = crate::screens::dialog::advertises(store, "review.start.v1");
    if !(method_ok && feature_ok) {
        return Some("This server does not advertise native code review.");
    }
    // A10 — `sessionNotReady` is the Session's own readiness (connected, an
    // open Session), not a previous turn: a review is a NEW turn with its own
    // fresh id (`native-review.ts:177`, `crypto.randomUUID()`).
    if !store.is_live() || store.active_session().is_none() {
        return Some("Wait for this Session to finish recovery before starting review.");
    }
    if ui.turn_active() {
        return Some(
            "Wait for this Session's active turn and queued prompts to settle before starting review.",
        );
    }
    // A20: this Session's own interactions (the ledger, by recorded origin)
    // or its live-prompt flags — never another Session's wait.
    let waits = store.active_session().is_some_and(|s| store.domains.approval.waiting(&s));
    if waits || ui.approval_pending() || ui.question_pending() {
        return Some(
            "Wait for this Session's pending questions and approvals to settle before starting review.",
        );
    }
    None
}

/// Resolve one binding id. `None` = not declared (authored copy stays).
pub fn query(_ctx: &Ctx<'_>, id: &str) -> Option<Value> {
    // NO FlowUi lock here: bindings::query already holds it when it
    // delegates to this arm (std Mutex is not reentrant — a second lock
    // self-deadlocks; caught by f30a's coverage test + a thread sample).
    let st = state();

    let text = || -> Option<String> {
        Some(match id {
            "review.scope" => format!("{} ▾", st.scope.as_ref().unwrap_or(&Scope::LastTurn).label()),
            // Header totals over the fetched preview
            // (`DiffReviewDialog.tsx:32-42,79-80`); None keeps the authored.
            "review.add" => {
                let a: u64 = st.files.iter().map(|f| f.add).sum();
                (a > 0 || !st.files.is_empty()).then(|| format!("+{a}"))?
            }
            "review.del" => {
                let d: u64 = st.files.iter().map(|f| f.del).sum();
                (!st.files.is_empty()).then(|| format!("-{d}"))?
            }
            "review.file1.path" => st.files.first()?.path.clone(),
            "review.file2.path" => st.files.get(1)?.path.clone(),
            "review.file3.path" => st.files.get(2)?.path.clone(),
            "review.file1.add" => st.files.first().map(|f| format!("+{}", f.add))?,
            "review.file2.add" => st.files.get(1).map(|f| format!("+{}", f.add))?,
            "review.file3.add" => st.files.get(2).map(|f| format!("+{}", f.add))?,
            "review.file1.del" => st.files.first().map(|f| format!("-{}", f.del))?,
            "review.file2.del" => st.files.get(1).map(|f| format!("-{}", f.del))?,
            "review.file3.del" => st.files.get(2).map(|f| format!("-{}", f.del))?,
            other if other.starts_with("review.line") => {
                let i: usize = other.trim_start_matches("review.line").parse().ok()?;
                st.lines.get(i)?.content.clone()
            }
            other if other.starts_with("review.num") => {
                let i: usize = other.trim_start_matches("review.num").parse().ok()?;
                st.lines.get(i).map(Line::gutter)?
            }
            other if other.starts_with("review.mark") => {
                let i: usize = other.trim_start_matches("review.mark").parse().ok()?;
                st.lines.get(i).map(|l| l.mark().to_owned())?
            }
            "review.start_label" => "Start native review".to_owned(),
            // The diff header names the SELECTED file (the rendered hunks'),
            // not a design placeholder.
            "review.file_path" => st.selected_file.clone()?,
            // The real fold: how many preview rows the card does not show.
            "review.fold" => {
                if st.hidden > 0 {
                    format!("⋮ {} unmodified lines ⋮", st.hidden)
                } else {
                    String::new()
                }
            }
            // Findings come from a review RESULT; the wire carries none until
            // the server reports one (`native-review.ts:63` — a server-owned
            // workflow). No result -> the authored sample rows go EMPTY (the
            // web's running/empty state), never a fake finding.
            "review.finding_high.path"
            | "review.finding_high.text"
            | "review.finding_high.badge"
            | "review.finding_low.badge"
            | "review.finding_low.path"
            | "review.finding_low.text" => String::new(),
            // 3.2's status row: the typed blocked reason wins
            // (`NativeReviewDialog.tsx:84-97` shows it as role=status), then
            // the accepted receipt's specialists count.
            "review.status" => {
                if let Some(b) = st.blocked {
                    return Some(b.to_owned());
                }
                match st.agents {
                    // "Reviewing {files} files · {agents} specialists": the
                    // file count is the folded preview's, the specialist count
                    // the accepted review/start receipt's (agent_count).
                    Some(a) if !st.files.is_empty() => Some(crate::i18n::tr_with(
                        "Reviewing {value0} files · {value1} specialists",
                        &[("value0", &st.files.len().to_string()), ("value1", &a.to_string())],
                    )),
                    Some(a) => Some(crate::i18n::tr1("Reviewing · {value0} specialists", &a.to_string())),
                    None => None,
                }?
            }
            _ => return None,
        })
    };
    text().map(Value::String)
}

// --------------------------------------------------------------------- actions

/// The pure action table.
#[derive(Debug)]
pub enum Effect {
    /// `diff.scope` — cycle the pill and re-fetch the preview for the scope.
    ScopeCycle,
    /// `review.start` — `review/start` as a NEW turn: a fresh protocol turn
    /// UUID and the optional trimmed instructions (`history.ts:249-268`,
    /// `native-review.ts:174-188`; no default prompt is ever fabricated).
    StartReview { session_id: String, turn_id: String, prompt: Option<String> },
    /// The start was withheld; the typed reason goes to the status row.
    Blocked(&'static str),
    Unhandled(String),
}

pub fn resolve(action: &str, _index: usize, ctx: &Ctx<'_>) -> Effect {
    match action {
        "diff.scope" => {
            let next = {
                let mut st = state();
                let next = st.scope.as_ref().unwrap_or(&Scope::LastTurn).cycle();
                st.scope = Some(next.clone());
                next
            };
            let _ = next;
            Effect::ScopeCycle
        }
        "review.start" => {
            let session_id = ctx.store.active_session().unwrap_or_default();
            let ui = ctx.ui.lock().unwrap();
            let blocked = blocked_reason(ctx.store, &ui);
            drop(ui);
            match blocked {
                Some(reason) => Effect::Blocked(reason),
                None => {
                    let typed = state().prompt.trim().to_owned();
                    Effect::StartReview {
                        session_id,
                        turn_id: octos_ui_protocol::ui_protocol::TurnId::new().0.to_string(),
                        prompt: (!typed.is_empty()).then_some(typed),
                    }
                }
            }
        }
        other => Effect::Unhandled(other.to_owned()),
    }
}

/// UI-local half: a blocked start writes its typed reason into the status row
/// (`NativeReviewDialog.tsx:84-97`).
pub fn apply(effect: &Effect) {
    match effect {
        Effect::Blocked(reason) => state().blocked = Some(reason),
        // An admitted review closes the dialog at once (`start()` ->
        // `onClose()`); its progress and errors appear in the Session.
        Effect::StartReview { .. } => {
            {
                let mut st = state();
                st.blocked = None;
                st.prompt.clear();
            }
            if crate::screens::dialog::current() == Some(crate::screens::dialog::Dialog::Review) {
                crate::screens::dialog::close();
            }
        }
        _ => {}
    }
}

/// The transport half, over the production client.
pub async fn perform(effect: Effect, conv: &Conversation) -> Result<(), String> {
    match effect {
        Effect::ScopeCycle => {
            // Re-fetch the preview for the (cycled) scope.
            let (session, preview_id) = {
                let st = state();
                (conv.session_id(), st.preview_id.clone())
            };
            let Some(preview_id) = preview_id else {
                // No preview the wire has announced — the authored stays.
                return Ok(());
            };
            let v = conv
                .client()
                .request("diff/preview/get", json!({"session_id": session, "preview_id": preview_id}))
                .await
                .map_err(|e| format!("diff/preview/get: {e}"))?;
            fold_preview(&v);
            Ok(())
        }
        Effect::StartReview { session_id, turn_id, prompt } => {
            // The Session records the request first (`use-turn-controller.ts`
            // `addSystemMessage("Native code review", text || …)`): the typed
            // instructions verbatim, or the web's own line — never invented.
            let line = match prompt.as_deref() {
                Some(p) => format!("Native code review: {p}"),
                None => "Native code review: Review requested for current project changes.".to_owned(),
            };
            let timeline = &conv.store.domains.session.timeline;
            timeline.append(&session_id, Some(turn_id.clone()), octoscode_store::EntryKind::SYSTEM_NOTICE, line);
            let mut params = json!({"session_id": session_id, "turn_id": turn_id, "delivery": "inline"});
            if let Some(p) = &prompt {
                params["prompt"] = json!(p);
            }
            let result = async {
                let v = conv
                    .client()
                    .request("review/start", params)
                    .await
                    .map_err(|e| crate::screens::dialog::display_error(&e.to_string()))?;
                // `parseReviewStartResult` + the controller's checks: this
                // Session, this turn, the native code_review workflow.
                let agents = v["agent_count"].as_u64();
                if v["session_id"] != json!(session_id)
                    || v["turn_id"] != json!(turn_id)
                    || v["workflow"] != "code_review"
                    || v["backend"] != "native"
                    || !v["accepted"].is_boolean()
                    || agents.is_none()
                {
                    return Err("Native review returned another turn or workflow.".to_owned());
                }
                if v["accepted"] != json!(true) {
                    return Err("The server did not accept native review.".to_owned());
                }
                Ok(agents.unwrap_or(0) as u32)
            }
            .await;
            match result {
                Ok(agents) => {
                    {
                        let mut st = state();
                        st.agents = Some(agents);
                        st.blocked = None;
                        st.review_turn = Some(turn_id.clone());
                    }
                    conv.store
                        .domains
                        .review
                        .note_review(StartedReview { session_id, turn_id, agent_count: agents });
                    Ok(())
                }
                Err(e) => {
                    // The failure stays on the Session (the web's
                    // "Turn not sent" system message).
                    timeline.append(
                        &session_id,
                        Some(turn_id),
                        octoscode_store::EntryKind::SYSTEM_NOTICE,
                        format!("Native code review not started: {e}"),
                    );
                    Err(format!("review/start: {e}"))
                }
            }
        }
        Effect::Blocked(_) | Effect::Unhandled(_) => Ok(()),
    }
}

/// lib.rs helper: resolve + apply + spawn in one call (the workspace shape).
pub fn spawn(effect: Effect, rt: &tokio::runtime::Runtime, conv: std::sync::Arc<Conversation>) {
    apply(&effect);
    rt.spawn(async move {
        let what = format!("{effect:?}");
        match perform(effect, &conv).await {
            Ok(()) => makepad_widgets::log!("[octoscode] review action done: {what}"),
            Err(e) => makepad_widgets::log!("[octoscode] screens/review: {e}"),
        }
        // A5: the receipt folds after the response frame woke the UI — wake it
        // again so an open review dialog shows the receipt.
        makepad_widgets::SignalToUI::set_ui_signal();
    });
}

/// Fold a `diff/preview/get` result into the screen cache (files with counts,
/// flattened lines). Shapes are the octos-core types (`ui_protocol.rs:2700+`).
/// The card's diff-body row slots (`ln_0..ln_7` / `dl_0..dl_7`).
const ROW_SLOTS: usize = 8;

pub fn fold_preview(v: &Value) {
    struct RawFile {
        path: String,
        lines: Vec<Line>,
    }
    let mut files = Vec::new();
    let mut raws: Vec<RawFile> = Vec::new();
    let mut total = 0u64;
    for file in v["preview"]["files"].as_array().unwrap_or(&Vec::new()) {
        let (add, del) = file_counts(file);
        let mut lines = Vec::new();
        for hunk in file["hunks"].as_array().unwrap_or(&Vec::new()) {
            for line in hunk["lines"].as_array().unwrap_or(&Vec::new()) {
                lines.push(Line {
                    kind: line["kind"].as_str().unwrap_or("context").to_string(),
                    content: line["content"].as_str().unwrap_or_default().to_string(),
                    old_line: line["old_line"].as_u64().map(|n| n as u32),
                    new_line: line["new_line"].as_u64().map(|n| n as u32),
                });
            }
        }
        total += lines.len() as u64;
        files.push(FileRow {
            path: file["path"].as_str().unwrap_or_default().to_string(),
            add,
            del,
        });
        raws.push(RawFile { path: files.last().unwrap().path.clone(), lines });
    }
    // The rendered file: the first one that carries a change, else the first
    // (a preview of untouched files still shows its first file, honestly
    // empty).
    let sel = raws
        .iter()
        .position(|f| f.lines.iter().any(|l| l.kind != "context"))
        .unwrap_or(0);
    let mut shown: Vec<Line> = Vec::new();
    if let Some(f) = raws.get(sel) {
        if f.lines.len() <= ROW_SLOTS {
            shown = f.lines.clone();
        } else {
            // Window so the FIRST CHANGE is visible, with up to two context
            // lines above it (#28 diff-view's changed-window + fold shape).
            let first = f
                .lines
                .iter()
                .position(|l| l.kind != "context")
                .unwrap_or(0);
            let start = first.saturating_sub(2);
            let end = (start + ROW_SLOTS).min(f.lines.len());
            shown = f.lines[start..end].to_vec();
        }
    }
    let hidden = total - shown.len() as u64;
    let mut st = state();
    st.files = files;
    st.selected_file = raws.get(sel).map(|f| f.path.clone());
    st.lines = shown;
    st.hidden = hidden;
}

// ------------------------------------------------------------------- lowering

/// The copy-slot → binding table (copy ids read off the two authored cards).
pub const COPY_SLOTS: &[(&str, &str)] = &[
    // autonomy-01 Review panel
    ("scope_label_text", "review.scope"),
    ("t_add_text", "review.add"),
    ("t_del_text", "review.del"),
    ("file_1_path_text", "review.file1.path"),
    ("file_1_add_text", "review.file1.add"),
    ("file_1_del_text", "review.file1.del"),
    ("file_2_path_text", "review.file2.path"),
    ("file_2_add_text", "review.file2.add"),
    ("file_2_del_text", "review.file2.del"),
    ("file_3_path_text", "review.file3.path"),
    ("file_3_add_text", "review.file3.add"),
    ("file_3_del_text", "review.file3.del"),
    ("dl_0_text", "review.line0"),
    ("dl_1_text", "review.line1"),
    ("dl_2_text", "review.line2"),
    ("dl_3_text", "review.line3"),
    ("dl_4_text", "review.line4"),
    ("dl_5_text", "review.line5"),
    ("dl_6_text", "review.line6"),
    ("dl_7_text", "review.line7"),
    ("ln_0_text", "review.num0"),
    ("ln_1_text", "review.num1"),
    ("ln_2_text", "review.num2"),
    ("ln_3_text", "review.num3"),
    ("ln_4_text", "review.num4"),
    ("ln_5_text", "review.num5"),
    ("ln_6_text", "review.num6"),
    ("ln_7_text", "review.num7"),
    ("mk_2_text", "review.mark2"),
    ("mk_3_text", "review.mark3"),
    ("mk_4_text", "review.mark4"),
    ("mk_5_text", "review.mark5"),
    ("mk_6_text", "review.mark6"),
    ("diff_file_path_text", "review.file_path"),
    ("t_fold_text", "review.fold"),
    // autonomy-02 Code review run
    ("t_status_text", "review.status"),
    ("start_review_label_text", "review.start_label"),
    ("finding_high_path_text", "review.finding_high.path"),
    ("finding_high_text_text", "review.finding_high.text"),
    ("finding_low_path_text", "review.finding_low.path"),
    ("finding_low_text_text", "review.finding_low.text"),
    ("finding_high_badge_label_text", "review.finding_high.badge"),
    ("finding_low_badge_label_text", "review.finding_low.badge"),
];

fn cards_root() -> std::path::PathBuf {
    crate::design::dir("stage-b/autonomy/cards")
}

/// The card source with the CURRENT values in its `copy` slots + its data and
/// kit dir (the capture host consumes all three).
pub fn lower_card_src(card: &str) -> Result<(String, Value, std::path::PathBuf), String> {
    let dir = cards_root().join(card);
    let read = |rel: &str| -> Result<String, String> {
        std::fs::read_to_string(dir.join(rel)).map_err(|e| format!("read {card}/{rel}: {e}"))
    };
    let card_src = read("page.card")?;
    let data: Value = serde_json::from_str(&read("page.data.json")?)
        .map_err(|e| format!("parse {card} data: {e}"))?;
    Ok((card_src, data, dir.join("kit")))
}

/// Lower one screen card to Splash DSL with the live values injected — the
/// same `l0::prepare` → `inspectable` → `to_makepad_ui` chain the module's
/// other screens run (the renderer behind the accepted Gate-B PNGs).
/// The kit component ids the diff rows are built from (the authored card's
/// own trio per style: context = bare ln/dl texts; removed/added = a chip
/// Surface wrapping ln+mk+dl — chip_130 is the removed chip, chip_132 the
/// added one, `page.card:217-231`).
const ROW_CTX_LN: &str = "Textd6b85f1bbf60";
const ROW_CTX_DL: &str = "Textbd31eef74fbf";
const ROW_RED: &str = "Surface4db4e42a8189";
const ROW_RED_LN: &str = "Text1eead614118f";
const ROW_RED_MK: &str = "Text9ac4cebca82f";
const ROW_RED_DL: &str = "Text0ac44d04eeea";
const ROW_GREEN: &str = "Surface04a27fc304ff";
const ROW_GREEN_LN: &str = "Text90ff5f3e7b35";
const ROW_GREEN_MK: &str = "Text3349daa3095a";
const ROW_GREEN_DL: &str = "Text6d68fc1c53dd";

/// Rebuild the `diff_rows` group with ONE ROW PER LINE of the selected
/// file's real hunks (`ln_i`/`dl_i` texts keep flowing through their
/// `copy.*_text` slots; the +/- mark is baked literally — the card authors
/// only `mk_2..mk_6`). Context rows are bare texts; changed rows get the
/// design's chip. 0 rows -> an empty group (the honest empty diff). Returns
/// the new source plus one `(row index, kind, content chars)` descriptor per
/// emitted row — the caller rewrites EVERY row placement to the component
/// the row actually emits (`prepare` requires placement-per-instance AND
/// component agreement) and synthesises the changed rows' chip + mk.
pub fn rebuild_diff_rows(card_src: &str) -> (String, Vec<(usize, String, u64)>) {
    let st = state();
    let open = "Group3d2637879433(instance: \"diff_rows\") {";
    let start = match card_src.find(open) {
        Some(i) => i,
        // the group is absent: nothing to rebuild, no chips emitted
        None => return (card_src.to_owned(), Vec::new()),
    };
    // Find the group's matching close brace.
    let mut depth = 0i32;
    let mut end = start;
    for (i, c) in card_src[start..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end = start + i + 1;
                    break;
                }
            }
            _ => {}
        }
    }
    let mut body = String::from(open);
    let mut rows: Vec<(usize, String, u64)> = Vec::new();
    body.push('\n');
    for (i, line) in st.lines.iter().enumerate() {
        match line.kind.as_str() {
            "removed" | "added" => {
                let (surface, ln, mk, dl) = if line.kind == "removed" {
                    (ROW_RED, ROW_RED_LN, ROW_RED_MK, ROW_RED_DL)
                } else {
                    (ROW_GREEN, ROW_GREEN_LN, ROW_GREEN_MK, ROW_GREEN_DL)
                };
                let mark = if line.kind == "removed" { "-" } else { "+" };
                rows.push((i, line.kind.clone(), line.content.chars().count() as u64));
                body.push_str(&format!(
                    "      {surface}(instance: \"chip_{i}\") {{\n        \
                     {ln}(instance: \"ln_{i}\", text: copy.ln_{i}_text)\n        \
                     {mk}(instance: \"mk_{i}\", text: \"{mark}\")\n        \
                     {dl}(instance: \"dl_{i}\", text: copy.dl_{i}_text)\n      }}\n"
                ));
            }
            _ => {
                rows.push((i, "context".to_owned(), line.content.chars().count() as u64));
                body.push_str(&format!(
                    "      {ROW_CTX_LN}(instance: \"ln_{i}\", text: copy.ln_{i}_text)\n      \
                     {ROW_CTX_DL}(instance: \"dl_{i}\", text: copy.dl_{i}_text)\n"
                ));
            }
        }
    }
    body.push('}');
    (format!("{}{}{}", &card_src[..start], body, &card_src[end..]), rows)
}

pub fn lower_screen(card: &str, ctx: &Ctx<'_>) -> Result<String, String> {
    let (mut tree, code_texts) = lower_tree(card, ctx)?;
    octoscript_makepad::l0::inspectable(&mut tree);
    let ui = crate::design::with_fonts(octoscript_makepad::design::to_makepad_ui(&tree))
        .map_err(|e| format!("to_makepad_ui {card}: {e}"))?;
    let prefix = format!("scr_{}", card.trim_start_matches("autonomy-"));
    // #31d workflow 1: the review cards are LIGHT-authored (autonomy-01 bg
    // #fcfcfc) — the app-wide token set rewrites them in dark mode. (The
    // dark-atlas faces autonomy-03/04/05 keep their literals — see theme.rs.)
    // #31d2 ③: the live rebuild estimates each code row's box from chars*8
    // (the authored mono ratio); live Inter runs wider, so a long line clips
    // mid-glyph at the box edge. Ellipsize the diff code rows (the entry's
    // "ellipsize or scroll like light mode") — depth-tracked instance scan,
    // the same production-DSL idiom components.rs uses.
    Ok(crate::screens::theme::retint_dsl(&diff_row_ellipsis(
        &ui.replace("beauty_0", &prefix),
        &code_texts,
    )))
}

/// A5: the card's prepared tree with the live values applied and its AUTHORED
/// ids intact (before `inspectable`), plus the live diff-row texts the
/// ellipsis pass keys on — the dialog host (`screens::dialog`) wires controls
/// by those ids and lowers slot-relative.
pub fn lower_tree(
    card: &str,
    ctx: &Ctx<'_>,
) -> Result<(octoscript_render::UiNode, Vec<String>), String> {
    let (mut card_src, mut data, kit_dir) = lower_card_src(card)?;
    // #30a2 ①: the diff body renders the SELECTED file's real hunks, one row
    // per line (before the copy injection, which then fills ln/dl texts).
    if card == "autonomy-01" {
        let (src2, rows) = rebuild_diff_rows(&card_src);
        card_src = src2;
        // prepare requires a placement per instance AND the placement's
        // component must equal the emitted instance's component id. The
        // surgery re-assigns components per row kind, so EVERY row placement
        // is rewritten here: keep the authored geometry (the design's row
        // pitch), swap the component to what the row emits, size the content
        // width from the REAL line (chars*8px + padding — the authored
        // dl_4 ratio: 25 chars -> 200px; no more mid-token clipping), drop
        // the authored chips, synthesise chip + mk for the changed rows.
        let obj = data
            .get_mut("$kit")
            .and_then(|k| k.get_mut("placements"))
            .and_then(|p| p.as_object_mut())
            .ok_or_else(|| "autonomy-01: no $kit.placements".to_string())?;
        // #32d item 12: the authored panel starts 57.4px ABOVE the canvas
        // (review_panel y:-57.4), so the panel — and the "Review" title row
        // with it — renders shifted up and the title clips at the top edge
        // (the 30a capture). Clamp the panel to the canvas top; its children
        // keep their in-panel offsets, so the title lands at its authored
        // 21px and the panel bottom reaches the canvas bottom.
        if let Some(y) = obj
            .get_mut("review_panel")
            .and_then(|c| c.get_mut("layout"))
            .and_then(|l| l.get_mut("y"))
        {
            if y.as_f64().is_some_and(|v| v < 0.0) {
                *y = json!(0.0);
            }
        }
        for k in ["chip_130", "chip_131", "chip_132"] {
            obj.remove(k);
        }
        for (i, kind, chars) in &rows {
            let (ln_c, dl_c, mk_c) = match kind.as_str() {
                "removed" => (ROW_RED_LN, ROW_RED_DL, ROW_RED_MK),
                "added" => (ROW_GREEN_LN, ROW_GREEN_DL, ROW_GREEN_MK),
                _ => (ROW_CTX_LN, ROW_CTX_DL, ROW_RED_MK),
            };
            // ln: authored geometry, emitted component
            let ln_key = format!("ln_{i}");
            let mut pl = obj.remove(&ln_key).unwrap_or_else(|| {
                json!({"component": "", "layout": {
                    "x": 21.0, "y": 353.79 + (*i as f64) * 34.96, "w": 24.47, "h": 20.28}})
            });
            let ln_y = pl["layout"]["y"].as_f64().unwrap_or(353.79);
            pl["component"] = json!(ln_c);
            // room for the old|new pair ("12|12" at the design's code size)
            pl["layout"]["w"] = json!(40.0);
            obj.insert(ln_key, pl);
            // dl: authored position, REAL content width (no mid-token clip)
            let dl_key = format!("dl_{i}");
            let mut pl = obj.remove(&dl_key).unwrap_or_else(|| {
                json!({"component": "", "layout": {
                    "x": 90.43, "y": 353.0 + (*i as f64) * 34.96, "w": 247.94, "h": 20.28}})
            });
            pl["component"] = json!(dl_c);
            // #30a3 ②: ONE shared left edge for every code row — the authored
            // x drifted 90/131/133 across row kinds (the outer note's "some
            // rows start further right"). Content stays verbatim; code
            // indentation now comes only from the text itself.
            pl["layout"]["x"] = json!(90.43);
            pl["layout"]["w"] = json!(((*chars as f64) * 8.0 + 24.0).clamp(48.0, 300.0));
            obj.insert(dl_key, pl);
            if kind != "context" {
                let mk_key = format!("mk_{i}");
                let mut pl = obj.remove(&mk_key).unwrap_or_else(|| {
                    json!({"component": "", "layout": {
                        "x": 76.0, "y": ln_y, "w": 12.0, "h": 31.0}})
                });
                pl["component"] = json!(mk_c);
                obj.insert(mk_key, pl);
                let surface = if *kind == "added" { ROW_GREEN } else { ROW_RED };
                let w = ((*chars as f64) * 8.0 + 24.0).clamp(48.0, 330.0);
                obj.insert(
                    format!("chip_{i}"),
                    json!({"component": surface, "layout": {
                        "x": 76.0, "y": ln_y - 3.0, "w": w, "h": 33.0}}),
                );
            }
        }
    }
    // #30a2 ③: "Start native review" (`NativeReviewDialog.tsx:90`) is wider
    // than the authored 123px control — widen to 168px, keep the right edge
    // (215+168 = 383 = the authored edge), so the 19-char label is never
    // clipped by its own button.
    if card == "autonomy-02" {
        if let Some(pl) = data.get_mut("$kit").and_then(|k| k.get_mut("placements")) {
            for k in ["start_review", "start_review_control", "start_review_surface"] {
                if let Some(l) = pl.get_mut(k).and_then(|c| c.get_mut("layout")) {
                    l["x"] = json!(215.0);
                    l["w"] = json!(168.0);
                }
            }
            if let Some(l) = pl
                .get_mut("start_review_label")
                .and_then(|c| c.get_mut("layout"))
            {
                l["x"] = json!(231.0);
                l["w"] = json!(136.0);
            }
            // #30a3 ③: no findings source exists on the wire (native-review
            // .ts:63 — a server-owned workflow), so the EMPTY state is the
            // web's: NO findings section at all. Zero the sample cards'
            // surfaces AND every child (an unclipped makepad parent does not
            // hide its children) and blank the badge chrome — never an empty
            // High/Low card. The composed status row above stays the
            // running state.
            if matches!(query(ctx, "review.finding_high.path"),
                        Some(Value::String(ref s)) if s.is_empty())
            {
                for k in [
                    "finding_high", "finding_high_badge", "finding_high_badge_label",
                    "finding_high_path", "finding_high_text",
                    "finding_low", "finding_low_badge", "finding_low_badge_label",
                    "finding_low_path", "finding_low_text",
                ] {
                    if let Some(c) = pl.get_mut(k).and_then(|c| c.get_mut("layout")) {
                        c["w"] = json!(0.0);
                        c["h"] = json!(0.0);
                    }
                }
            }
        }
    }
    for (copy_id, binding) in COPY_SLOTS {
        let wants = match card {
            "autonomy-01" => binding.starts_with("review."),
            "autonomy-02" => {
                *binding == "review.status"
                    || *binding == "review.start_label"
                    || binding.starts_with("review.finding")
            }
            _ => false,
        };
        if !wants {
            continue;
        }
        if let Some(v) = query(ctx, binding) {
            if let Value::String(s) = v {
                if let Some(next) = crate::l0_host::set_copy(&card_src, copy_id, &s) {
                    card_src = next;
                }
            }
        }
    }
    // #31d2 ③: the LIVE diff-row texts (the same values the copies above
    // injected) — the ellipsis post-pass locates the code-row labels by their
    // text literal, because the lowered DSL names instances POSITIONALLY
    // (scr_01_0_x := Label — a dump proved no dl_ id survives lowering).
    let code_texts: Vec<String> = (0..8)
        .filter_map(|i| query(ctx, &format!("review.line{i}")))
        .filter_map(|v| if let Value::String(t) = v { Some(t) } else { None })
        .collect();
    let prepared = octoscript_makepad::l0::prepare(&card_src, &data, &kit_dir)
        .map_err(|e| format!("prepare {card}: {e}"))?;
    Ok((prepared.tree, code_texts))
}

/// Append `max_lines: 1 text_overflow: TextOverflow.Ellipsis` to every diff
/// code-row label, located by its LIVE TEXT literal (the lowering names
/// instances positionally — `scr_01_0_x := Label` — so an id-based matcher
/// never hits; a dump proved it). The live rebuild sizes each code box from
/// chars*8 (the authored mono ratio) while live Inter runs wider, so a long
/// line clips mid-glyph; the entry's "ellipsize or scroll like light mode".
/// Idempotent: a literal already carrying the property is skipped.
fn diff_row_ellipsis(ui: &str, code_texts: &[String]) -> String {
    const PROP: &str = "max_lines: 1 text_overflow: TextOverflow.Ellipsis";
    let mut out = ui.to_owned();
    for t in code_texts {
        if t.trim().is_empty() {
            continue;
        }
        let lit = format!(
            "text: \"{}\"",
            t.replace('\\', "\\\\").replace('"', "\\\"")
        );
        if out.contains(&lit) && !out.contains(&format!("{lit} {PROP}")) {
            out = out.replace(&lit, &format!("{lit} {PROP}"));
        }
    }
    out
}
