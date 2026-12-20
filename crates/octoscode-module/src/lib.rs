//! octoscode-module — the `AppModule` (re-homed from the D9 shape-(i) spike).
//!
//! It owns a [`Store`] and a transport on a background tokio runtime, renders
//! the connection state + session count **from the store**, and exposes store
//! data to cards only through [`bindings`] (a card never sees a Rust type).
//! L0 cards mount here later; this card ships no card.
//!
//! ## Card #12: the conversation
//!
//! The module now drives a [`flow::Conversation`] — the gate's end-to-end path
//! (connect → pick profile → open a workspace → `turn/start` → deltas → tool
//! rows → `turn/interrupt` → `turn/completed`) — and renders the
//! **fallback** view ([`fallback`]) **only through binding ids**. The view
//! emits binding **action ids**; [`perform_action`] maps them back to flow
//! calls. That is 8.8 condition 2 end to end: the view names ids, the module
//! owns the meaning.
//!
//! Threading rule (from the spike): the UI thread never blocks. The tokio
//! runtime owns the transport; its event waker (`SignalToUI`) wakes the UI,
//! which drains events into the store and re-reads bindings into widgets.
pub use makepad_widgets;

#[cfg(feature = "octosense-module")]
mod octosense;
#[cfg(feature = "octosense-module")]
pub use octosense::{OctoscodeModule, OCTOSCODE_MODULE};

/// What OctoSense's makepad adds and this module reads when OctoSense hosts it:
/// a view's scroll offset, and a row's right-click menu (a GestureView's). The
/// standalone app builds against the plain fork (`tools/prepare-makepad-fork.sh`),
/// which has neither: there a selection the keyboard moves isn't scrolled into
/// view, and a row has no right-click menu.
mod host_makepad {
    use makepad_widgets::*;

    /// Whether a row may hold a GestureView menu.
    pub const ROW_MENUS: bool = cfg!(feature = "octosense-module");

    #[cfg(feature = "octosense-module")]
    pub fn scroll_y(view: &ViewRef) -> Option<f64> {
        Some(view.scroll_pos().y)
    }
    #[cfg(not(feature = "octosense-module"))]
    pub fn scroll_y(_view: &ViewRef) -> Option<f64> {
        None
    }

    #[cfg(feature = "octosense-module")]
    pub fn row_menu_up(cx: &mut Cx) -> bool {
        makepad_widgets::gesture_view::view_menu_up(cx)
    }
    #[cfg(not(feature = "octosense-module"))]
    pub fn row_menu_up(_cx: &mut Cx) -> bool {
        false
    }

    #[cfg(feature = "octosense-module")]
    pub fn forget_row_menu(cx: &mut Cx) {
        makepad_widgets::gesture_view::forget_view_menu(cx);
    }
    #[cfg(not(feature = "octosense-module"))]
    pub fn forget_row_menu(_cx: &mut Cx) {}
}
use makepad_widgets::*;
use std::sync::{Arc, Mutex};

use octoscode_store::Store;

pub mod actions;
// A25 — attention: desktop/phone notices, focus acknowledgement, the
// Settings row's states (the web's features/attention).
pub mod attention;
// A9 — the host half of the A9 surfaces (Activity, …): mount + routing.
pub mod a9_host;
// A12 — the outage host: the connection banner's mount/taps and the offline
// refusals (impl OctoscodeView, like a9_host).
pub mod a12_host;
// A26 — the live re-theme (footer theme toggle, display palettes), the
// sidebar footer entries and the error toasts (impl OctoscodeView).
pub mod a26_host;
// A30 — the sidebar peer dock's host half: mount, taps, ⌥P/⌥Y/⌥N, its clock
// (impl OctoscodeView, like a9_host).
pub mod a30_host;
pub mod bindings;
pub mod cards;
// A7: the highlighted code block body widget.
pub mod code_view;
// A3: the board-2 chrome (sidebar body, header, Settings, Stop confirm).
pub mod chrome;
pub mod components;
pub mod conv_layout;
pub mod credentials;
pub mod design;
pub mod desk;
// A7: composer draft recovery across restarts.
pub mod drafts;
pub mod fallback;
pub mod fluid;
pub mod l0_host;
pub mod flow;
// A7: the answer's markdown display rules + code-block colouring.
pub mod highlight;
// A24: the UI language + the web's Chinese catalog (tr(), keyed by the English).
pub mod i18n;
pub mod markdown;
// A7: the driver-seat handover before one send (composer-seat-handover.ts).
pub mod seat;
pub mod mount;
// A35b: the per-event cost probe (OCTOSCODE_PERF=1) and board 1's compose/mount counters.
pub mod perf;
pub mod screen;
pub mod screens;

use flow::{Conversation, FlowUi};
// A top-level `::` path is not a `#[rust]` field type the `Script` derive's
// parser accepts (its `eat_type` reads one ident + optional generics), so the
// cache types are aliased to bare idents here.
use mount::MountCache as ComponentMounts;
use screen::Cache as ScreenCache;
/// A5 — the dialog's wired action ids (a bare alias: the `Script` derive's
/// field parser takes one ident + generics, not a `::` path).
type DialogEvents = std::collections::HashSet<String>;
use conv_layout::Metrics as ConvMetrics;
use chrome::ChromeRuntime;

/// #P4h1 row 306 — install the recents store and purge the legacy v1 cache at
/// startup (the web's App.tsx:1019-1023). This is the production caller that
/// keeps `clear_recent_workspaces` off the test-only list (RULES 3); an honest
/// failure is logged, never silently swallowed.
///
/// #M1: this MUST NOT live in the `script_mod!` body. A bare Rust block there is
/// not DSL, so the script parser choked on the `:` of the `::log::warn!` path
/// and `mod.widgets.OctoscodeView` never bound ("variable OctoscodeView not
/// found in scope", `SplashVmId(1)`) — the mounted card rendered 0 non-zero
/// rects. Wrapping it in `#{ … }` does not help either: `script_mod!` splices a
/// script EXPRESSION, so a block's unit value has no `script_to_value`. A Rust
/// call belongs in a Rust fn, invoked from Rust.
fn init_recents_persistence() {
    if !screens::recents::init_persistence() {
        ::log::warn!("octoscode: workspace recents: legacy v1 cache could not be purged");
    }
}

script_mod! {
    use mod.prelude.widgets.*
    // #31d — assign the theme roles BEFORE this class body dereferences any
    // `theme.*` ref (class defaults capture at evaluation; the wm_theme bridge
    // documents the same ordering constraint). Loads the persisted preference.
    #(screens::theme::eval_roles(vm))
    // #P4h1 row 306 — install the recents store and purge the legacy v1 cache
    // at startup (the web's App.tsx:1019-1023); the warn lives in the helper.
    // The production caller that keeps `clear_recent_workspaces` off the
    // test-only list (RULES 3); an honest failure is logged, never silently
    // swallowed. #FX1 portability: this was a bare `{ if .. ::log::warn! }`
    // block, which the script parser reads as SCRIPT tokens (IfTest /
    // EmitUnary / Operator(:)) and fails to parse — the app came up a
    // 46-widget husk with 11 [E] DSL errors and no screen_dock
    // (fx1-evidence/walk-conv.log). The `#(call)` splice is the one shape
    // both dialects parse (the eval_roles precedent above).
    #(screens::recents::init_persistence_logged())
    // The Mac look on a desktop (`crate::desk`; chrome.rs has the same gate).
    let desk = #(crate::desk::active())
    fn by(phone, pointer){ if desk { pointer } else { phone } }
    let svg_own = vec4(-1.0, -1.0, -1.0, -1.0)
    let mac_wash = #(crate::desk::color("wash"))
    let mac_wash_down = #(crate::desk::color("wash_down"))
    let mac_selected = #(crate::desk::color("selected"))
    let mac_sidebar = #(crate::desk::color("sidebar"))
    let mac_surface = #(crate::desk::color("surface"))
    let mac_content = #(crate::desk::color("content"))
    let mac_bar = #(crate::desk::color("bar"))
    let mac_dim = #(crate::desk::color("dim"))
    let mac_border = #(crate::desk::color("border"))
    let mac_link = #(crate::desk::color("link"))
    let mac_muted = #(crate::desk::color("muted"))
    let mac_bar_h = #(crate::desk::bar_h())
    let OcFirstRunSide = if desk { SolidView{draw_bg.color: mac_sidebar} } else { View{} }
    let OcPane = if desk { SolidView{draw_bg.color: mac_content} } else { View{} }
    let OcFirstRunRule = if desk { SolidView{draw_bg.color: mac_border} } else { View{} }
    // The desktop's phone preview draws a simulated keyboard over its app
    // viewport. Native mobile shells already reflow or pan for their IME.
    let native_mobile = #(cfg!(any(target_os = "android", target_os = "ios", target_env = "ohos")))
    let OcBase = if desk || native_mobile { View{} } else { KeyboardView{ keyboard_resize: true } }
    mod.widgets.OctoscodeView = set_type_default() do #(OctoscodeView::register_widget(vm)) {
        ..mod.widgets.RectView
        width: Fill height: Fill
        draw_bg.color: by(theme.color_bg_app, mac_content)
        // Card #28e (board 4): the root is an OVERLAY — base chrome, a dimmer,
        // and the floating command palette stack on one origin; `first_run`
        // replaces `base` before a connection.
        flow: Overlay
        // The base chrome (everything except the overlays and the first-run
        // card). The first-run frame hides it (`base.set_visible(false)`).
        base := OcBase {
        width: Fill height: Fill
        // Card #28e (board 4): no global padding — the sidebar is flush with
        // the window edge (#F7F7F8, 260 px) and the review drawer is flush
        // right; each column carries its own inset.
        padding: 0
        // A3: no gap — the conversation header bar is the window's top edge.
        flow: Down spacing: 0
        // Card #21c item 7: the debug header is GONE from the visible UI. The
        // connection state / session count stay as 1px labels so `/g` still
        // carries them and `sync_labels` keeps a target (board: "connection
        // state can go to /g metadata").
        header_meta := View {
            width: 0 height: 0 flow: Right
            status := Label { width: 0 height: 0 draw_text.text_style.font_size: 1 text: ""  draw_text.color: theme.color_text_muted}
            sessions := Label { width: 0 height: 0 draw_text.text_style.font_size: 1 text: ""  draw_text.color: theme.color_text_muted}
        }
        // Card #17 (D12): native columns + virtualized L0 items. The host owns
        // structure + scale; each list item's LOOK comes from an L0 component
        // lowered in-process (`components.rs`, the same chain as a card). Left =
        // thread list, center = timeline with the composer docked at its bottom,
        // right = the review slot (empty for now).
        //
        // Card #21c items 2/3/6: the component IS the item — no native `kind`
        // label, no row chrome, and each row's height comes from its lowered
        // component (`Splash height: Fit`), so a bubble hugs its text and prose
        // is not clipped.
        columns := View {
            width: Fill height: Fill
            flow: Right spacing: 0

            // A3 (board 2): the sidebar paints in `sidebar_dock` (a left
            // overlay, below) so the SAME widget is the desktop column AND
            // the phone drawer; at >= 760 px this spacer reserves its room
            // (280 + the 1 px rule), the web's 280 px `.root`.
            sidebar_spacer := View {
                width: by(281, 221) height: Fill
            }

            conversation_column := View {
                width: Fill height: Fill flow: Down spacing: 0
                // A1: the transcript list spans the whole pane (its scrollbar
                // sits at the pane's edge, never over a bubble), and each row
                // centers its content in the web's column
                // (`clamp(736px, 62vw, 1040px)`, ≥24 px gutters —
                // `conv_layout::Metrics`): `draw_walk` sets every row's side
                // padding from the live window width. The composer dock below
                // centers the composer the same way (`--dsw-layout-chat-wide`).
                align: Align{x: 0.5 y: 0.0}
                // A3: the conversation header (the web's 52 px
                // `.conversation-header`): menu trigger (compact), title,
                // Review + Settings — plus the held banner and the new-chat
                // defaults strip under it (board 2 screens 10/12).
                oc_header := mod.widgets.OcHeaderBar {}
                conversation_inner := View {
                    width: Fill height: Fill flow: Overlay
                // Card #21c item 2: the component IS the item. No native `kind`
                // label and no row chrome — the row is just the lowered
                // component plus a transparent hit target.
                timeline_list := PortalList {
                    width: Fill height: Fill flow: Down drag_scrolling: true
                    // Card #21c L2: tail the newest item so a newly appended
                    // turn scrolls into view. `auto_tail` only tails while
                    // already at the end (portal_list.rs:770), so scrolling up
                    // to read is preserved.
                    auto_tail: true
                    TimelineItemTpl := View {
                        // Card #21c item 3: the row height comes from the lowered
                        // component (`Splash height: Fit` measures its root), so a
                        // bubble hugs its text and prose is not clipped.
                        // A1: `padding` left/right is set per draw to center
                        // the row in the column (draw_walk).
                        width: Fill height: Fit flow: Overlay
                        padding: Inset{left: 24 right: 24}
                        item_splash := Splash { width: Fill height: Fit }
                        // A1: no hit target here. A Fill Button in this Fit
                        // row took the phone shell's touch height (48 px
                        // Android / 44 iOS over 40 px tool rows: the rows
                        // grew and gaps split the tool card); the clickable
                        // rows carry their own hit over a fixed-height
                        // header (`tool_hit`, `worked_hit`, fluid.rs).
                    }
                }
                // A1: the empty conversation (Timeline.tsx:111-134,
                // conversation-02) — centered in the transcript area, shown
                // while the session has no rows.
                empty_state := View {
                    width: Fill height: Fill flow: Down
                    align: Align{x: 0.5 y: 0.42}
                    visible: false
                    empty_splash := Splash { width: Fill height: Fit }
                }
                } // conversation_inner
                // A6 — the Trajectory tab replaces the transcript (and the
                // composer) while chosen (`App.tsx:2546-2557`, `:2642`).
                traj_view := View {
                    width: Fill height: Fill flow: Down
                    visible: false
                    traj_splash := Splash { width: Fill height: Fill }
                }
                // A1: the composer dock — the fluid `composer` component
                // (fluid.rs) centered at the web's composer width, its side
                // padding set from the live metrics in sync_chrome. The hit
                // targets (`plus_hit`, `approval_pill_hit`, `mic_hit`,
                // `send_hit`) are real controls INSIDE the component now, laid
                // out by its own flow — no overlay at artboard coordinates.
                composer_dock := View {
                    width: Fill height: Fit flow: Down
                    padding: Inset{left: 24 right: 24 top: 10 bottom: 16}
                    // A6 — the plan checklist rides the sticky composer
                    // (`App.tsx:2653-2667`); the approval / question takeover
                    // REPLACES the composer form while the turn waits on the
                    // person (`App.tsx:2759-2826`).
                    // (A `Splash` ignores `set_visible` — the trait default is
                    // a no-op — so each slot hides through a plain View.)
                    // A12 — the connection banner ("Reconnecting to Octos"):
                    // the web's recovery banner sits where the composer form
                    // is while a live connection is re-dialing
                    // (`App.tsx:2724-2754`); it heads the dock.
                    link_row := View {
                        width: Fill height: Fit visible: false
                        link_splash := Splash { width: Fill height: Fit }
                    }
                    plan_row := View {
                        width: Fill height: Fit visible: false
                        plan_splash := Splash { width: Fill height: Fit }
                    }
                    // A29 — the /btw aside of the ACTIVE Session, above its
                    // composer (web `App.tsx:2707`, inside `composer-wrap`;
                    // screens/btw.rs). Hidden while the Session holds none.
                    aside_row := View {
                        width: Fill height: Fit visible: false
                        padding: Inset{bottom: 10}
                        aside_splash := Splash { width: Fill height: Fit }
                    }
                    takeover_row := View {
                        width: Fill height: Fit visible: false
                        takeover_splash := Splash { width: Fill height: Fit }
                    }
                    // A4 — board-3 screen 8: the session strip (model · state ·
                    // permissions) above the composer (SessionStatusStrip.tsx,
                    // the web's composer footer, App.tsx:2963-2982).
                    // #21: a widget-tree search barrier (A35b's board-1
                    // dock). A turn's start and end REMOUNT the strip, and a
                    // remount drops the path cache of every ancestor up to
                    // the first barrier: without one, the module root's
                    // ~290 per-event lookups each walked the whole tree again
                    // (measured: 218k nodes, ~35 ms per Signal). Its splash
                    // and tap are looked up FROM the row (`strip_row_ref`).
                    strip_row := View {
                        width: Fill height: Fit
                        skip_widget_tree_search: true
                        strip_splash := Splash { width: Fill height: Fit }
                    }
                    // A7 — above the composer card: the turn recovery notice,
                    // the queued chip (conversation-08 `1 queued · Steer now
                    // · ✕`) and the read-only peer row (fluid.rs
                    // `composer_extras`).
                    queue_splash := Splash { width: Fill height: Fit }
                    composer_row := View {
                        width: Fill height: Fit flow: Down
                        composer_splash := Splash { width: Fill height: Fit }
                    }
                }
            } // conversation_column


            // #28e3 item 1: flow spacers — at wide windows they reserve the
            // docked panels' room (the panels themselves paint in right-aligned
            // overlay docks exactly over the spacer); on narrow windows the
            // spacers hide and the panels overlay with the dimmer, so the
            // center keeps its 420px minimum. The #29d screen mount slot moved
            // to the first-run card area (#28e4): the #28e shell owns the
            // review panel now, and the entry mounts the screens there.
            columns_review_spacer := View {
                width: 560 height: Fill
                visible: false
            }
            columns_settings_spacer := View {
                width: 420 height: Fill
                visible: false
            }
        } // columns

        } // base

        // A3 (board 2 screen 5): the compact drawer's scrim — the web's
        // NavigationSurface backdrop (closeOnBackdrop). Shown only while the
        // drawer is open below 760 px; a tap closes it.
        drawer_scrim := View {
            width: Fill height: Fill flow: Overlay
            visible: false
            SolidView { width: Fill height: Fill draw_bg.color: #1D1D1F59 }
            drawer_scrim_hit := mod.widgets.OcBackdrop {}
        }
        // A3 (board 2 screens 1-5): the product sidebar. One widget, two
        // seats: at >= 760 px a 280 px column over `sidebar_spacer`; below,
        // the drawer (min(320, w - 48), the web's `.drawer`) over the scrim.
        sidebar_dock := View {
            width: Fit height: Fill flow: Right
            visible: false
            threads_column := RoundedView {
                width: by(280, 220) height: Fill flow: Down spacing: 0
                padding: Inset{left: by(10, 8) right: by(10, 8) top: by(6, 0) bottom: 8}
                draw_bg +: {color: by(theme.color_bg_app, mac_sidebar) border_radius: by(1.0, 0.0)}
                // The brand row (the board's "OctosCode"); the drawer adds
                // its close button on the right.
                sidebar_header := View {
                    width: Fill height: by(46, mac_bar_h) flow: Right align: Align{x: by(0.0, 1.0) y: 0.5}
                    padding: Inset{left: 8}
                    // On a desktop the window's title names the app: the row
                    // keeps only the sidebar's toggle, where a Mac has it.
                    sidebar_brand_icon := View {
                        width: Fit height: Fit visible: by(true, false)
                        Svg {
                            width: 24 height: 24 margin: Inset{right: 8}
                            animating: false
                            draw_svg.svg: file_resource(#(crate::chrome::icon("brand")))
                            draw_svg.preserve_viewbox: true
                        }
                    }
                    sidebar_brand_name := Label {
                        width: Fill height: Fit text: "OctosCode" padding: 0 visible: by(true, false)
                        draw_text.text_style: theme.oc_text_brand
                        draw_text.color: theme.color_fg_app
                    }
                    // Desktop: collapse to the rail (the web's sidebar
                    // toggle, ProductSidebar.tsx:532).
                    sidebar_collapse_slot := View {
                        width: by(32, 28) height: by(32, 28) flow: Overlay align: Align{x: 0.5 y: 0.5}
                        Svg {
                            width: by(17, 16) height: by(17, 16)
                            animating: false
                            draw_svg.svg: file_resource(#(crate::chrome::icon("panel_muted")))
                            draw_svg.preserve_viewbox: true
                        }
                        sidebar_collapse := mod.widgets.OcHitRound {}
                    }
                    drawer_close_slot := View {
                        width: by(32, 28) height: by(32, 28) flow: Overlay align: Align{x: 0.5 y: 0.5}
                        visible: false
                        Svg {
                            width: 16 height: 16
                            animating: false
                            draw_svg.svg: file_resource(#(crate::chrome::icon("x_fg")))
                            draw_svg.preserve_viewbox: true
                        }
                        drawer_close := mod.widgets.OcHitRound {}
                    }
                }
                // The collapsed rail (desktop): chrome.rs `OcSidebarRail`.
                oc_sidebar_rail := mod.widgets.OcSidebarRail { visible: false }
                // New chat, Search chats, By workspace | All + Recent, and
                // the tree (`thread_list`): chrome.rs `OcSidebarBody`.
                oc_sidebar_body := mod.widgets.OcSidebarBody {}
                // A30: the peer dock (web ProductSidebar.tsx:959-967) —
                // between the session tree and the footer; mounted by
                // a30_host.rs `sync_peer_dock`, hidden with no peers.
                peer_dock_row := View {
                    width: Fill height: Fit visible: false
                    peer_dock_splash := Splash { width: Fill height: Fit }
                }
                // A5 (judge, board 2): the old GOALS / LOOPS / FLEET sections
                // (card #28e) are gone — they are not in the approved board-2
                // sidebar and squeezed its tree. Goals, loops and monitors
                // open from the autonomy dialogs (/goal /loop /monitor), the
                // fleet from A4's footer Fleet pane.
                // + Add workspace (chrome.rs `OcSidebarFoot`).
                oc_sidebar_foot := mod.widgets.OcSidebarFoot {}
                // A4: the footer's "Fleet" destination (fleet-navigation.ts:21-25
                // `{label: "Fleet", icon: "✦"}`, ProductSidebar.tsx:970-983) —
                // opens the board-3 Fleet pane. Same row metrics as the
                // `+ Add workspace` row above it.
                history_nav := View {
                    width: Fill height: by(34, 28) flow: Overlay
                    history_nav_row := View {
                        width: Fill height: Fill flow: Right spacing: by(10, 7)
                        align: Align{y: 0.5}
                        padding: Inset{left: 8}
                        Svg {
                            width: by(15, 16) height: by(15, 16)
                            animating: false
                            draw_svg.svg: file_resource(#(crate::design::icon_resource("b3_clock.svg")))
                            draw_svg.preserve_viewbox: true
                            // A26: the look's glyph ink (the file's #1D1D1F
                            // vanished on a dark sidebar).
                            draw_svg.color: by(#(crate::chrome::ink("glyph")), mac_link)
                        }
                        history_nav_label := Label {
                            width: Fit height: Fit padding: 0 clip_y: by(true, false) text: "Session history"
                            draw_text.text_style: theme.oc_text_row
                            draw_text.text_style.font_size: by(10.5, 9.75)
                            draw_text.color: theme.color_fg_app
                        }
                    }
                    // Flat states (no bevel gradient, no focus fill), as the
                    // chrome's own hits.
                    history_nav_hit := Button {
                        width: Fill height: Fill text: "" padding: 0 margin: 0
                        draw_bg.color: #00000000
                        draw_bg.color_hover: #00000000
                        draw_bg.color_down: by(#8080801F, mac_wash_down)
                        draw_bg.color_focus: #00000000
                        draw_bg.color_2: #00000000
                        draw_bg.color_2_hover: #00000000
                        draw_bg.color_2_down: by(#8080801F, mac_wash_down)
                        draw_bg.color_2_focus: #00000000
                        draw_bg.border_size: 0.0
                        draw_bg.border_radius: by(8.0, 3.0)
                        draw_bg.border_color: #00000000
                        draw_bg.border_color_hover: #00000000
                        draw_bg.border_color_down: #00000000
                        draw_bg.border_color_focus: #00000000
                        draw_bg.border_color_2: #00000000
                        draw_bg.border_color_2_hover: #00000000
                        draw_bg.border_color_2_down: #00000000
                        draw_bg.border_color_2_focus: #00000000
                    }
                }
                fleet_nav := View {
                    width: Fill height: by(34, 28) flow: Overlay
                    fleet_nav_sel := RoundedView {
                        width: Fill height: Fill visible: false
                        draw_bg +: {color: mac_selected border_radius: 3.0}
                    }
                    fleet_nav_row := View {
                        width: Fill height: Fill flow: Right spacing: by(10, 7)
                        align: Align{y: 0.5}
                        padding: Inset{left: 8}
                        Svg {
                            width: by(15, 16) height: by(15, 16)
                            animating: false
                            draw_svg.svg: file_resource(#(crate::design::icon_resource("b3_sparkle.svg")))
                            draw_svg.preserve_viewbox: true
                            // A26: the look's glyph ink (the file's #1D1D1F
                            // vanished on a dark sidebar).
                            draw_svg.color: by(#(crate::chrome::ink("glyph")), mac_link)
                        }
                        fleet_nav_label := Label {
                            width: Fit height: Fit padding: 0 clip_y: by(true, false) text: "Fleet"
                            draw_text.text_style: theme.oc_text_row
                            draw_text.text_style.font_size: by(10.5, 9.75)
                            draw_text.color: theme.color_fg_app
                        }
                    }
                    // Flat states (no bevel gradient, no focus fill), as the
                    // chrome's own hits.
                    fleet_nav_hit := Button {
                        width: Fill height: Fill text: "" padding: 0 margin: 0
                        draw_bg.color: #00000000
                        draw_bg.color_hover: #00000000
                        draw_bg.color_down: by(#8080801F, mac_wash_down)
                        draw_bg.color_focus: #00000000
                        draw_bg.color_2: #00000000
                        draw_bg.color_2_hover: #00000000
                        draw_bg.color_2_down: by(#8080801F, mac_wash_down)
                        draw_bg.color_2_focus: #00000000
                        draw_bg.border_size: 0.0
                        draw_bg.border_radius: by(8.0, 3.0)
                        draw_bg.border_color: #00000000
                        draw_bg.border_color_hover: #00000000
                        draw_bg.border_color_down: #00000000
                        draw_bg.border_color_focus: #00000000
                        draw_bg.border_color_2: #00000000
                        draw_bg.border_color_2_hover: #00000000
                        draw_bg.border_color_2_down: #00000000
                        draw_bg.border_color_2_focus: #00000000
                    }
                }
                // A26: the web's footer order after Fleet — the theme toggle
                // and Settings (chrome.rs `OcSidebarFootNav`).
                oc_sidebar_footnav := mod.widgets.OcSidebarFootNav {}
            }
            // The 1 px hairline between the sidebar and the conversation.
            sidebar_rule := SolidView {
                width: 1 height: Fill
                draw_bg.color: theme.color_outset_1
            }
        }

        sidebar_resize := SolidView {
            width: 8 height: Fill
            margin: Inset{left: by(277, 217)}
            visible: false
            draw_bg.color: #00000000
        }

        // The collapsed rail under a window's lights: the toolbar's band runs
        // on over it, so they lie on one surface and no rule crosses them.
        rail_cap := SolidView {
            width: 45 height: #(crate::desk::bar_h() + 1.0) flow: Down
            visible: false
            draw_bg.color: mac_bar
            View {width: Fill height: Fill}
            SolidView {width: Fill height: 1 draw_bg.color: mac_border}
        }

        // Card #28e item 5 (board 4 frame 3): a dimmer between the base chrome
        // and the floating palette (the "conversation dimmed slightly" layer).
        dimmer := SolidView {
            width: Fill height: Fill
            visible: false
            draw_bg.color: by(#1D1D1F40, mac_dim)
        }

        // #28e3 item 1: the review panel and the settings drawer paint in
        // right-aligned overlay docks ABOVE the base chrome (later siblings
        // draw on top), so a narrow window overlays them with the dimmer
        // instead of squeezing the center below its 420px minimum. Wide
        // windows show the same docked pixels via the columns spacers.
        review_dock := View {
            // Fill/Fill + internal right align: the palette_dock's proven
            // overlay pattern (a Fit-width wrapper here loses the root's
            // overlay positioning and lands top-left). The dock hides with
            // its panel, so it never shadows clicks while hidden.
            width: Fill height: Fill
            align: Align{x: 1.0 y: 0.0}
            visible: false

            // Card #28e item 3 (board 4 frame 1): the 560 px Review panel, toggled by the
            // Review affordance. #36c: the body was header-only ("Empty for
            // now — the header + scope pill only"), so a live preview showed
            // "+62 -5" with no file rows and no diff. The panel now mounts a
            // PortalList of file rows + the selected file's diff, fed from the
            // screen cache through the same `bindings::query` path the other
            // lists use (`turn.active` at :2142) — `bindings.rs:172-173` routes
            // `review::query`, so `review.file{N}.path/add/del` and
            // `review.line{N}` resolve live. The web reference is
            // `DiffReviewDialog.tsx:125-146` (`preview.files.map(...)` as
            // `<details className="diff-file">` rows, hunks beneath) with the
            // explicit empty state at :120-122; the 8 line slots are the card's
            // own `review.line0..7` bindings.
            review_panel := SolidView {
                width: 560 height: Fill flow: Down spacing: 6
                visible: true
                draw_bg.color: theme.color_bg_app
                review_header := View {
                    width: Fill height: Fit flow: Right spacing: 8
                    Label {
                        width: Fit height: Fit text: "Review"
                        draw_text.text_style.font_size: 14
                        // #36c r1: a Label's default is
                        // `theme.color_label_outer` (the linked rev,
                        // `widgets/src/label.rs:23`), and THIS APP never assigns
                        // that role: `desktop_style.rs:201-215` installs a style
                        // sheet only from `MAKEPAD_WIDGET_STYLE` or an
                        // iOS/Android `OsType`, and on macOS falls to `_ =>
                        // None` (line 209), so no sheet is ever installed and
                        // the role stays unset. Measured on the same capture:
                        // labels WITH an explicit colour draw ink (`+62 −5` 357
                        // dark px, the row's `M` 135), labels WITHOUT draw none
                        // (`Review` 0, `Last turn` 0, `path` 0, `line_text` 0).
                        // So every label in the panel needs an explicit colour.
                        draw_text.color: theme.color_fg_app
                    }
                    // #36c r1: the totals are the LIVE sums over the fetched
                    // preview — `review.rs:341-348` folds `review.add` /
                    // `review.del` from `st.files` (the web sums the same
                    // preview, DiffReviewDialog.tsx:34-41), and draw_walk sets
                    // them below. This used to hardcode the board's static
                    // "+62 -5", which is why a review with different files still
                    // showed 62/5 and made the empty body look inconsistent.
                    // #36c r1: an explicit colour is REQUIRED here — the
                    // default `theme.color_label_outer` is never assigned (see
                    // the "Review" label above), so this is the one header label
                    // that already drew ink (357 dark px on the capture).
                    // Empty until the first fetch lands — `sync_labels` writes the
                    // live `+n −n` sums (see the arms above). No placeholder
                    // number is honest: the board's "+62 −5" was fiction, and so
                    // would be any other hardcoded total. The web shows no
                    // totals before the preview either (DiffReviewDialog.tsx:78).
                    review_totals := Label {
                        width: Fit height: Fit text: ""
                        draw_text.text_style.font_size: 11
                        draw_text.color: theme.color_text_muted
                    }
                    review_scope := View {
                        width: Fit height: Fit flow: Overlay
                        review_scope_pill := RoundedView {
                            width: Fit height: Fit flow: Right spacing: 4
                            padding: Inset{left: 10 right: 10 top: 4 bottom: 4}
                            draw_bg +: {color: theme.color_bg_even border_radius: 999.0}
                            // #28e2 item 1: "▾" was tofu (Inter lacks it) —
                            // the kit chevron SVG instead.
                            Label {
                                width: Fit height: Fit text: "Last turn"
                                draw_text.text_style.font_size: 11
                                // #36c r1: explicit colour — without it this
                                // label drew ZERO ink (the default role is
                                // never assigned; see the "Review" label above).
                                draw_text.color: theme.color_fg_app
                            }
                            Svg {
                                width: 8 height: 8
                                animating: false
                                draw_svg.svg: file_resource(#(crate::design::icon_resource("chevron_down.svg")))
                                draw_svg.preserve_viewbox: true
                            }
                        }
                        // #28e2 item 4: the toggle hit target is the pill
                        // itself now — the old transparent button carried its
                        // own "Review" text, the duplicate the review flagged.
                        review_toggle_hit := Button {
                            width: Fill height: Fill text: ""
                            draw_bg.color: #00000000
                            draw_bg.color_hover: #00000010
                            draw_bg.color_down: #00000020
                            draw_bg.border_size: 0.0
                            draw_bg.color_2: #00000000
                            draw_bg.border_color: #00000000
                            draw_bg.border_color_2: #00000000
                        }
                    }
                    // #28e2 item 1: "✕" was tofu — the close SVG instead.
                    review_close_wrap := View {
                        width: 28 height: 28 flow: Overlay
                        review_close_icon := Svg {
                            width: 12 height: 12
                            align: Align{x: 0.5 y: 0.5}
                            animating: false
                            draw_svg.svg: file_resource(#(crate::design::icon_resource("icon_close.svg")))
                            draw_svg.preserve_viewbox: true
                        }
                        review_close := Button {
                            width: Fill height: Fill text: ""
                            draw_bg.color: #00000000
                            draw_bg.color_hover: #00000010
                            draw_bg.color_down: #00000020
                            draw_bg.border_size: 0.0
                            draw_bg.color_2: #00000000
                            draw_bg.border_color: #00000000
                            draw_bg.border_color_2: #00000000
                        }
                    }
                }
                // #36c: the review BODY — a file-row list plus the selected
                // file's diff, both fed from the screen cache in draw_walk.
                //
                // A `PortalList` under a Fit-height parent computes zero visible
                // rows (the f3 captures behind `palette_list:704`), so both
                // lists below carry an explicit height.
                review_files := PortalList {
                    width: Fill height: 132 flow: Down
                    ReviewFileRowTpl := View {
                        width: Fill height: 32 flow: Right spacing: 8
                        padding: Inset{left: 12 right: 12}
                        review_file_status := Label { width: 14 height: Fit text: "M" draw_text.text_style.font_size: 11 draw_text.color: theme.color_text_muted }
                        // #36c r1: the counts come BEFORE the Fill path. With
                        // `path` first, the row's fixed parts (14+44+44 plus
                        // 3x8 spacing) exceeded the 336px inner width, so the
                        // Fill resolved NEGATIVE and the two count labels were
                        // pushed to r=[0,0,0,0] — text set but never drawn. The
                        // path takes Fill last and gets 210px.
                        review_file_add := Label { width: 44 height: Fit text: "" draw_text.text_style.font_size: 11 draw_text.color: #3a8a3a }
                        review_file_del := Label { width: 44 height: Fit text: "" draw_text.text_style.font_size: 11 draw_text.color: #b04040 }
                        review_file_path := Label { width: Fill height: Fit text: "" draw_text.text_style.font_size: 12 draw_text.color: theme.color_fg_app }
                    }
                }
                review_diff := PortalList {
                    width: Fill height: 372 flow: Down
                    ReviewLineRowTpl := View {
                        // The tint layers are a BACKDROP, so the row itself is a
                        // `flow: Overlay` stack: a `flow: Right` row laid the two
                        // SolidViews out as SIBLINGS (measured w=276 beside the
                        // labels, painting white) instead of behind them.
                        // The labels sit in their own inner `flow: Right` child,
                        // which keeps the web's 12px gutters.
                        width: Fill height: 20 flow: Overlay
                        // #36e item 2: the web's +/− line tint
                        // (`DiffReviewDialog.module.css:45-54`) — an ADDED line
                        // takes a success-coloured fill, a REMOVED line an
                        // error-coloured one, a CONTEXT line none. The web tints
                        // the changed WORD; a native row is one Label, so the row
                        // carries the fill (the nearest faithful form).
                        //
                        // Two PRE-COLOURED layers toggled with `set_visible`, the
                        // app's own precedent for a per-row fill
                        // (`palette_row_bg`, :809 + :2328) — the linked Makepad
                        // rev has no `set_bg_color`, so a per-row colour cannot be
                        // set after mounting.
                        //
                        // The colour is a LITERAL hex spliced in at lower time
                        // from `theme::resolved()` — NOT a `theme.*` role: a new
                        // role is not readable by a widget default here, and
                        // naming one aborted the module's `script_mod`
                        // (`property … not found in prototype chain` ->
                        // `OctoscodeView not found` -> the whole app unmounted).
                        // This is the same shape the design emitter uses when it
                        // writes `hex_rgba` literals
                        // (`octoscript-makepad/src/design.rs:733-735`), and
                        // `lib.rs:121` is the `#(...)` splice precedent.
                        // A HARD-CODED literal per palette, not a `#(...)`
                        // splice: measured, a spliced `draw_bg.color` delivers
                        // NOTHING here (a hardcoded literal in the same row
                        // paints — the A/B and the control layer both
                        // discriminate). `draw_walk` shows the pair matching
                        // `theme::resolved()` and the line's mark.
                        review_line_bg_add_light := SolidView {
                            width: Fill height: Fill
                            draw_bg.color: #cef2dc
                            visible: false
                        }
                        review_line_bg_del_light := SolidView {
                            width: Fill height: Fill
                            draw_bg.color: #fbd4d4
                            visible: false
                        }
                        review_line_bg_add_dark := SolidView {
                            width: Fill height: Fill
                            draw_bg.color: #1d442f
                            visible: false
                        }
                        review_line_bg_del_dark := SolidView {
                            width: Fill height: Fill
                            draw_bg.color: #462425
                            visible: false
                        }

                        // The row's own 12px gutters and right-aligned flow, in an
                        // inner child so the layers above stay full-bleed.
                        View {
                            width: Fill height: Fill flow: Right spacing: 8
                            padding: Inset{left: 12 right: 12}
                            review_line_num := Label { width: 34 height: Fit text: "" draw_text.text_style.font_size: 11 draw_text.color: theme.color_text_muted }
                            review_line_text := Label { width: Fill height: Fit text: "" draw_text.text_style.font_size: 11 draw_text.color: theme.color_fg_app }
                        }
                    }
                }
            }
        }
        // A3 (board 2 screens 6-11): Settings. Desktop: the web's centred
        // dialog (`SettingsSurface.module.css` .frame: min(800, 100vw - 48)
        // x min(800, 100dvh - 48), radius 24 -> 16 here) over the dimmer,
        // closed by the backdrop or the x; phone: a full-screen sheet with the
        // board's icon rail. The frame margin/size are set by sync_chrome.
        settings_dock := View {
            width: Fill height: Fill flow: Overlay
            align: Align{x: 0.5 y: by(0.5, 0.0)}
            visible: false
            settings_backdrop := mod.widgets.OcBackdrop {}
            settings_frame := View {
                width: Fill height: Fill flow: Overlay
                max_width: 800 max_height: 640
                // On a Mac the sheet's shadow falls outside this frame.
                clip_x: by(true, false) clip_y: by(true, false)
                margin: 24
                // Swallows clicks on the panel's empty areas so they never
                // reach the backdrop under it.
                settings_swallow := mod.widgets.OcBackdrop {}
                settings_drawer := mod.widgets.OcSettingsPanel {}
            }
        }

        // A3 (board 2 screen 7): the Stop-server confirm, centred over its
        // own scrim. Only `server_stop_confirm` here sends server/shutdown.
        stop_dock := View {
            width: Fill height: Fill flow: Overlay
            align: Align{x: 0.5 y: by(0.5, 0.0)}
            visible: false
            SolidView { width: Fill height: Fill draw_bg.color: by(#1D1D1F4D, mac_dim) }
            stop_backdrop := mod.widgets.OcBackdrop {}
            stop_frame := View {
                width: Fill height: Fit max_width: by(400, 260)
                clip_x: by(true, false) clip_y: by(true, false)
                margin: Inset{left: 16 right: 16 top: by(0, mac_bar_h)}
                stop_dialog := mod.widgets.OcStopConfirm {}
            }
        }

        // A3 (board 2 screen 4): the workspace overflow menu, anchored to the
        // clicked "⋯" by sync_chrome (margin within this full-window layer);
        // a click anywhere else closes it. A chat row's context menu shares
        // the layer, anchored at the press. `sb_menu_ctx` sees every press
        // here (`capture_overload`, under the rest) so a long press outside
        // the open menu closes it, or opens the chat row's menu under it (a
        // right-click is read from the press itself: `chrome::secondary_press`).
        // It only watches: it never takes the keyboard, so a press in a Mac's
        // rename field (`sb_rename_place`) leaves the keys in the field.
        sb_menu_dock := View {
            width: Fill height: Fill flow: Overlay
            visible: false
            sb_menu_ctx := View {width: Fill height: Fill cursor: MouseCursor.Default capture_overload: true grab_key_focus: false}
            sb_menu_dismiss := mod.widgets.OcBackdrop {}
            sb_menu := mod.widgets.OcWorkspaceMenu {}
            sb_sort_menu := mod.widgets.OcSortMenu {}
            // A Mac's rename in place (E7 6); a phone renames on the menu's card.
            sb_rename_place := mod.widgets.OcRenameInPlace {}
            sb_chat_menu := mod.widgets.OcChatMenu {visible: false}
        }

        // Card #28e item 5 (board 4 frame 3): the floating 560 px command
        // palette, near the top of the window. Cmd+K and "/" in an empty
        // composer open it; Esc closes. The search field + the command rows are
        // native shell chrome (no #16 component yet). CENTERED at any window
        // width: the dock wrapper centers the card (the old abs_pos(440,120)
        // was a 1440-only guess); the card's top margin keeps it near the top.
        palette_dock := View {
            width: Fill height: Fill
            // Hidden WITH its child (sync_chrome toggles the wrapper): a
            // Fill/Fill overlay wrapper that stays visible would put a draw
            // area over the whole window even while `palette` is invisible,
            // and headless f1 showed the composer's send click never landing.
            visible: false
            align: Align{x: 0.5 y: 0.0}
        palette := RoundedView {
            width: 560 height: Fit flow: Down spacing: 4
            visible: false
            margin: Inset{top: by(120, 60)}
            draw_bg +: {color: by(#FFFFFF, mac_surface) border_radius: by(12.0, 5.0) border_size: 1.0 border_color: theme.color_outset_1}
            padding: Inset{left: 8 right: 8 top: 8 bottom: by(8, 6)}
            // A TextInput has no `visible` of its own: this holds it, so a desktop
            // can take it away while the composer is the one typing the command.
            palette_search_box := View {
                width: Fill height: Fit
                palette_search := mod.widgets.OcPaletteField {
                    width: Fill height: by(34, 28) text: ""
                    empty_text: by("/", "Type a command")
                    draw_text.text_style.font_size: by(13, 9.75)
                }
            }
            palette_list := PortalList {
                width: Fill height: 204 flow: Down
                // A fixed 6×34 px viewport: a PortalList under a Fit-height
                // parent computes zero visible rows (the f3 captures showed the
                // search field and hint row with a blank gap between them).
                // #28e2 item 5: the first row is highlighted (board 4 frame 3)
                // — a toggleable background layer the draw step shows for
                // row 0 only.
                PaletteRowTpl := View {
                    width: Fill height: by(34, 28) flow: Overlay
                    palette_row_bg := RoundedView {
                        width: Fill height: Fill
                        margin: Inset{left: by(2, 0) right: by(2, 0)}
                        draw_bg +: {color: by(theme.color_bg_even, mac_selected) border_radius: by(8.0, 3.0)}
                        visible: false
                    }
                    palette_row_inner := View {
                        width: Fill height: Fill flow: Right spacing: 12
                        // A5: both labels centre on the row (a shared top
                        // inset put the 11 pt description above the 13 pt
                        // name's baseline). The name fits its text and the
                        // description takes the rest, right-aligned (setup-08;
                        // a fixed 150 px name column wrapped the description
                        // at phone width).
                        padding: Inset{left: by(6, 8) right: by(10, 14)}
                        align: Align{y: 0.5}
                        palette_row_name := Label { width: Fit height: Fit text: "" draw_text.text_style.font_size: by(13, 9.75)  draw_text.color: theme.color_fg_app}
                        palette_row_desc := Label { width: Fill height: Fit margin: Inset{top: by(0, 5)} align: Align{x: 1.0} text: "" draw_text.text_style.font_size: by(11, 8.25) draw_text.color: theme.color_text_muted }
                    }
                    // A5 — the row is clickable (the web's listbox option:
                    // a click runs the command, `CommandPalette.tsx`). Last
                    // child of the Overlay row, so it takes the press.
                    palette_row_hit := Button {
                        width: Fill height: Fill text: ""
                        draw_bg.color: #00000000
                        draw_bg.color_hover: by(#00000008, mac_wash)
                        draw_bg.color_down: by(#00000014, mac_wash_down)
                        draw_bg.border_radius: by(2.5, 3.0)
                        draw_bg.border_size: 0.0
                        draw_bg.color_2: #00000000
                        draw_bg.border_color: #00000000
                        draw_bg.border_color_2: #00000000
                    }
                }
            }
            palette_none := View {
                width: Fill height: 28 visible: false align: Align{x: 0.5 y: 0.5}
                palette_none_label := Label { width: Fit height: Fit text: "" draw_text.text_style.font_size: 9.75 draw_text.color: mac_muted }
            }
            // #28e2 item 1: the hint's arrows and return were tofu (Inter
            // lacks those glyphs) — small SVGs instead of text glyphs.
            // A5: setup-08's footer — a rule, then the hint centred.
            palette_rule := SolidView { width: Fill height: 1 draw_bg.color: theme.color_outset_1 }
            palette_hint := View {
                width: Fill height: Fit flow: Right spacing: 4
                // A5: the 9 px glyph SVGs centre on the 10 pt labels (they sat
                // on the line's top); the hint is centred (setup-08).
                align: Align{x: 0.5 y: 0.5}
                padding: Inset{top: 4 bottom: 2}
                Svg {
                    width: 9 height: 9
                    animating: false
                    draw_svg.svg: file_resource(#(crate::design::icon_resource("icon_arrow_up.svg")))
                    draw_svg.preserve_viewbox: true
                    draw_svg.color: by(svg_own, mac_muted)
                }
                Svg {
                    width: 9 height: 9
                    animating: false
                    draw_svg.svg: file_resource(#(crate::design::icon_resource("icon_arrow_down.svg")))
                    draw_svg.preserve_viewbox: true
                    draw_svg.color: by(svg_own, mac_muted)
                }
                Label { width: Fit height: Fit text: "to move" draw_text.text_style.font_size: by(10, 8.25) draw_text.color: theme.color_text_muted }
                Label { width: Fit height: Fit text: "·" draw_text.text_style.font_size: by(10, 8.25) draw_text.color: theme.color_text_muted }
                Svg {
                    width: 9 height: 9
                    animating: false
                    draw_svg.svg: file_resource(#(crate::design::icon_resource("icon_return.svg")))
                    draw_svg.preserve_viewbox: true
                    draw_svg.color: by(svg_own, mac_muted)
                }
                Label { width: Fit height: Fit text: "to run" draw_text.text_style.font_size: by(10, 8.25) draw_text.color: theme.color_text_muted }
                Label { width: Fit height: Fit visible: by(false, true) text: "·" draw_text.text_style.font_size: by(10, 8.25) draw_text.color: theme.color_text_muted }
                Label { width: Fit height: Fit text: by("· esc", "esc to close") draw_text.text_style.font_size: by(10, 8.25) draw_text.color: theme.color_text_muted }
            }
        } // palette
        } // palette_dock

        // Card #28e item 6 (board 4 frame 4): the first-run screen. Before a
        // connection the window shows only a centered 480-wide card area (the
        // Connect card comes from board 2 mapping in Stage C). This replaces
        // `base` (`base.set_visible(false)` while `store.is_live()` is false).
        first_run := View {
            width: Fill height: Fill flow: Right
            visible: false
            draw_bg.color: theme.color_bg_app
            // Board 4 frame 4: the sidebar is still there but EMPTY — only
            // "OctosCode" and a grey "No threads yet".
            first_run_sidebar := OcFirstRunSide {
                width: by(260, 220) height: Fill flow: Down spacing: 6
                draw_bg.color: by(theme.color_bg_odd, mac_sidebar)
                padding: Inset{left: by(12, 16) right: by(10, 16) top: by(12, mac_bar_h + 8) bottom: 12}
                View {
                    width: Fill height: 32 flow: Right spacing: 8 align: Align{y: 0.5} visible: by(true, false)
                    Svg {
                        width: 24 height: 24
                        animating: false
                        draw_svg.svg: file_resource(#(crate::chrome::icon("brand")))
                        draw_svg.preserve_viewbox: true
                    }
                    Label {
                        width: Fill height: Fit text: "OctosCode"
                        draw_text.text_style.font_size: 13
                        draw_text.color: theme.color_fg_app
                    }
                }
                Label {
                    width: Fill height: Fit text: by("No threads yet", "No chats yet.") padding: by(3.5, 0.0)
                    draw_text.text_style.font_size: by(13, 9.0)
                    draw_text.color: theme.color_text_muted
                }
            }
            first_run_rule := OcFirstRunRule {
                width: 1 height: Fill
                draw_bg.color: theme.color_outset_1
            }
            first_run_center := OcPane {
                // #28e6: the card area IS the screen_dock (the Overlay sibling
                // AFTER first_run, so it paints above this chrome) — the swap
                // probe proved the dock seats AND renders the Connect DSL
                // while every first-run-shaped slot mis-seated it to 133x700
                // (both probe arms, /snap + PNG). Nothing mounts here.
                width: Fill height: Fill flow: Down
            }
        }

        // #28e6: the screens' dock — AND, since the swap probe, the
        // first-run Connect card area. It sits AFTER first_run in this
        // Overlay so it paints above the first-run chrome; visible when
        // OCTOSCODE_SCREEN names a screen or on first run (sync_chrome).
        screen_dock := View {
            width: Fill height: Fill
            align: Align{x: 1.0 y: 0.0}
            visible: false
            // Fill/Fill: the reference host (screens_probe.rs:147) gives the
            // screen the full window; a Fit slot collapsed the mounted tree
            // to 0x0 (/snap-probed after the move out of review_column).
            // A3: Overlay so the in-app dock's close sits over the card.
            flow: Overlay
            screen_splash := Splash {
                width: Fill height: Fill
            }
            // A3: a screen docked IN-APP (+ Add workspace -> the folder
            // browser) gets a close; the env dev mount does not show it.
            screen_dock_close_slot := View {
                width: Fill height: Fit align: Align{x: 1.0 y: 0.0}
                padding: Inset{top: by(10, 6) right: by(10, 8)}
                visible: false
                View {
                    width: by(32, 28) height: by(32, 28) flow: Overlay align: Align{x: 0.5 y: 0.5}
                    Svg {
                        width: 14 height: 14
                        animating: false
                        draw_svg.svg: file_resource(#(crate::chrome::icon("x_fg")))
                        draw_svg.preserve_viewbox: true
                    }
                    screen_dock_close := mod.widgets.OcHitRound {}
                }
            }
        }

        // #M2 — the FLEET dock (autonomy-06, the peers card). This slot is
        // what was missing: `screens::fleet::lower` had ZERO call sites, so the
        // card was never shown even though its handlers were already routed
        // (`fleet::is_action` at :1538 -> resolve -> spawn). Fit/Follows height
        // rather than Fill, because the fleet card is a list that grows with the
        // peer count and must not stretch the window (the Fill/Fill slot above
        // is for a full-window screen; the review card uses the same measured
        // idiom in its column).
        fleet_dock := View {
            width: Fill height: Fit
            align: Align{x: 1.0 y: 0.0}
            visible: false
            fleet_splash := Splash {
                width: Fill height: Fit
            }
        }

        // A5 — the dialog host (`screens::dialog`): the Stage-B screens the
        // palette and the sidebar open (Models, Context, Skills, Goal, Loops,
        // Monitors, Fleet, Tasks, Code review) as modal dialogs over the
        // shell — the web's ModalSurface. The LAST overlay child, so it paints
        // on top and, with the default `EventOrder::Up`, receives presses
        // first: its backdrop swallows clicks meant for the chrome behind it.
        // The mounted DSL carries the backdrop, the frame and the close button.
        dialog_dock := View {
            width: Fill height: Fill
            visible: false
            dialog_splash := Splash {
                width: Fill height: Fill
            }
        }

        // #A2 — board 1's dock (pairing p4-01..05, the provider editor
        // p4-06/07, the workspace picker and the folder browser p4-08/09).
        // Last in this Overlay so it paints above everything; visible only
        // while a board-1 surface is open (`screens::board1::is_open`), so it
        // never shadows the chrome's clicks otherwise. Its content is the
        // native view `screens::board1::view` builds (a centred dialog on a
        // desktop window, a full-width sheet on a phone).
        // A35b: a widget-tree search barrier. Every surface change (a folder
        // listed, a row picked) REMOUNTS the splash, and a remount
        // invalidates the path cache of every ancestor up to the first
        // barrier: without one, the module root's ~270 per-event lookups
        // (the chrome sync, the docks) each walked the whole tree again,
        // ~1000 nodes apiece (measured: 230k nodes, 28 ms release / 300 ms
        // debug, per Signal after each pick). Its controls are looked up
        // FROM the dock (`board1_dock_ref`, `screens::board1::collect`).
        board1_dock := View {
            width: Fill height: Fill
            visible: false
            skip_widget_tree_search: true
            board1_splash := Splash {
                width: Fill height: Fill
            }
        }

        // A4 — the native board-3 dialogs (inventory, workspace create,
        // fleet, inspector, thinking effort, resume, images, history,
        // session switcher). LAST in the Overlay so the open dialog and its
        // backdrop paint over all chrome; hidden (with its Fill/Fill
        // wrapper) while no dialog is open, so it never shadows a click.
        board3_dock := View {
            width: Fill height: Fill
            visible: false
            board3_splash := Splash {
                width: Fill height: Fill
            }
        }

        // A6 — the task detail dialog (`TaskDetailDialog.tsx`, a modal over
        // the Trajectory). Hidden (with its Fill/Fill wrapper) while closed.
        surfaces_dock := View {
            width: Fill height: Fill
            visible: false
            surfaces_splash := Splash {
                width: Fill height: Fill
            }
        }

        // A9 — the A9 surfaces (Activity: the cross-session task scan; the
        // crash / unavailable / loading boundaries) as modal dialogs; LAST in
        // the Overlay so the open one and its backdrop paint over all chrome
        // (A6's surfaces included). Hidden (with its Fill/Fill wrapper) while
        // nothing is open, so it never shadows a click.
        a9_dock := View {
            width: Fill height: Fill
            visible: false
            a9_splash := Splash {
                width: Fill height: Fill
            }
        }

        // A26 — the error toasts (`screens::toasts`): a FIT-size dock placed
        // by margin under the conversation header (a visible full-window
        // wrapper would shadow every click under it — the palette_dock
        // note). Hidden while empty, and while a modal surface holds them.
        toast_dock := View {
            width: Fit height: Fit
            visible: false
            toast_splash := Splash {
                width: Fit height: Fit
            }
        }

    }
}

/// What the UI thread needs to drive the conversation, behind one lock.
#[derive(Default)]
pub(crate) struct Bridge {
    /// The conversation (transport + store + flow UI). `None` until `start`.
    conv: Option<Arc<Conversation>>,
    /// The store, so a binding read still works before the flow exists.
    pub(crate) store: Arc<Store>,
    /// The flow UI, for the same reason.
    pub(crate) ui: Arc<Mutex<FlowUi>>,
    /// #29a: the board-2 screens' state (2.1/2.2/2.3 drafts + validation +
    /// classification + onboarding results). The card reads it through
    /// `screens::connect::copies`; the action path writes it.
    pub(crate) screens: Arc<Mutex<screens::connect::ConnectUi>>,
}

/// Seed a store with `n` synthetic timeline rows and one session, for the
/// virtualization proof (`OCTOSCODE_SYNTHETIC_TIMELINE`). No transport: the
/// window draws the virtualized list on its own.
/// #31e — three pending approvals pushed STRAIGHT into the store's approval
/// domain (`OCTOSCODE_APPROVAL_SEED`; the `OCTOSCODE_SYNTHETIC_TIMELINE`
/// precedent: a proof-only seed). The keyboard decision's evidence needs the
/// SAME store rows the client's `approval/requested` handler would push; the
/// notification-distribution path belongs to the client domain's card, and
/// the fake server's frames never reached it (nine probe rounds showed the
/// store empty while the wire carried the pushes).
/// Which #D1 screen set owns a name in `OCTOSCODE_SCREEN`.
///
/// The nine phase4 cards are one board with three seams: the five pairing cards
/// (`screens::pairing`), the two provider-editor cards (`screens::provider`)
/// and the two folder-browser cards (`screens::browser`). Each set owns its own
/// action ids — `fd1_phase4_wiring.rs::the_three_sets_do_not_overlap` pins that
/// an id is never claimed twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase4Set {
    Pairing,
    Provider,
    Browser,
}

/// Map an `OCTOSCODE_SCREEN` name to the #D1 screen set that owns it, or `None`
/// when the name is not one of #D1's nine cards.
///
/// The names are the atlas's own screen numbers, so a screenshot in a report
/// names the same card the env var mounts. WHICH card of the set is mounted is
/// the set's own live state (`<set>::lower_mounted`), not this table's job —
/// that is why the enum is all this needs to carry.
fn phase4_screen(which: &str) -> Option<Phase4Set> {
    Some(match which {
        "p4-01" | "p4-02" | "p4-03" | "p4-04" | "p4-05" => Phase4Set::Pairing,
        "p4-06" | "p4-07" => Phase4Set::Provider,
        "p4-08" | "p4-09" => Phase4Set::Browser,
        _ => return None,
    })
}

fn seed_approvals(store: &Arc<Store>) {    use octoscode_store::domains::approval::PendingApproval;
    for id in ["a1-approve-me", "a2-approve-session", "a3-deny-me"] {
        store.domains.approval.push(PendingApproval {
            id: id.to_owned(),
            target: None,
            decided: false,
            auto_resolved: false,
            cancelled: false,
            preview_id: None,
        });
    }
}

fn seed_synthetic(store: &Arc<Store>, n: usize) {
    use octoscode_store::Session;
    store.set_connection("Live".into(), false);
    store.set_sessions(vec![Session {
        id: "synthetic:main".into(),
        title: Some("Synthetic 2000".into()),
        message_count: n,
        updated_at: None,
        last_prompt: None,
        active_turn: false,
    }]);
    store.set_active(Some("synthetic:main".into()));
    // One TURN per row, each with its own user message: the rows are then
    // DISTINCT (`synthetic row #i`), so a scroll is visible in the `/snap`
    // bodies — which is what makes the virtualization proof checkable.
    let tl = &store.domains.session.timeline;
    for i in 0..n {
        tl.upsert_user_message(
            "synthetic:main",
            &format!("t{i}"),
            &format!("synthetic row #{i}"),
            serde_json::json!({}),
        );
    }
}

/// Card #28e — the board-4 fixture (`design/stage-a/desktop/atlas-prompt.md`):
/// workspace "octos", the five thread titles, one settled turn (the "Worked
/// for" row), a session goal, two loops and three fleet peers. Rendered by the
/// SAME store reads the live path uses (`sync_chrome` / `timeline_rows`) — a
/// deterministic capture seed: no transport and no clicks (the remote-click
/// pipeline is known-red: the A/B against fb9b8ce dropped the same clicks).
fn seed_synthetic_live(store: &Arc<Store>) {
    use octoscode_store::Session;
    use octoscode_store::domains::autonomy::{GoalRecord, GoalState, LoopRecord};
    use octoscode_store::domains::peer::Peer;
    use octoscode_store::timeline::EntryKind;

    store.set_connection("Live".into(), true);
    let titles = [
        "Fix steer queue drop on reconnect",
        "Add session fork",
        "Review PR #2566",
        "Bump octos-core to a6ea8505",
        "Why is hydrate slow?",
    ];
    store.set_sessions(
        titles
            .iter()
            .map(|t| Session {
                id: format!("board:{t}"),
                title: Some((*t).to_owned()),
                message_count: 2,
                updated_at: None,
                last_prompt: None,
                active_turn: false,
            })
            .collect(),
    );
    let first = format!("board:{}", titles[0]);
    store.set_active(Some(first.clone()));

    // The conversation column (board 4 frame 1): a user bubble, an answer
    // paragraph, a settled turn.
    let answer = "The queued steers were dropped because the input buffer was \
        cleared on reconnect; `steer_queue.rs` now re-drains the buffer after \
        the socket is re-established, so commands issued offline reach the turn.";
    let tl = &store.domains.session.timeline;
    tl.upsert_user_message(
        &first,
        "t1",
        "Fix the steer queue so queued steers survive a reconnect",
        serde_json::json!({}),
    );
    tl.append(
        &first,
        Some("t1".to_owned()),
        EntryKind::ASSISTANT_TEXT,
        answer.to_owned(),
    );
    tl.finalize_assistant(&first, "t1", answer);
    // A1 capture seeds (no transport): `OCTOSCODE_SYNTHETIC_TOOLS` adds the
    // turn's tool calls; `=running` keeps the turn live (last call running),
    // `=zh` adds a settled Chinese turn after it.
    let tools = std::env::var("OCTOSCODE_SYNTHETIC_TOOLS").ok();
    let live_turn = tools.as_deref() == Some("running");
    if tools.is_some() {
        components::seed_tool_calls(store, &first, "t1", live_turn);
    }
    if !live_turn {
        tl.close_turn(&first, "t1");
        store.domains.turn.started("t1");
        store.domains.turn.set_terminal("t1", "completed");
    }
    match tools.as_deref() {
        Some("zh") => components::seed_zh_turn(store, &first, "t2"),
        Some("gfm") => components::seed_gfm_turn(store, &first, "t2"),
        _ => {}
    }

    // GOALS / LOOPS / FLEET (board 4 frame 3). #31a item 2: an EMPTY session
    // must show only THREADS — OCTOSCODE_SYNTHETIC_EMPTY=1 skips the autonomy
    // seed so the sections' data-driven visibility is provable (live store,
    // no goal/loops/fleet).
    if std::env::var("OCTOSCODE_SYNTHETIC_EMPTY").is_ok() {
        return;
    }
    store.domains.autonomy.set_goal(
        &first,
        GoalState {
            goal: Some(GoalRecord {
                goal_id: "g1".into(),
                objective: "Fix steer queue on reconnect".into(),
                status: "active".into(),
                token_budget: 0,
                tokens_used: 0,
                created_at_ms: 0,
                updated_at_ms: 0,
            }),
            ..Default::default()
        },
    );
    store.domains.autonomy.set_loops(vec![
        LoopRecord {
            loop_id: "l1".into(),
            session_id: first.clone(),
            profile_id: None,
            prompt: "Run CI smoke".into(),
            mode: "auto".into(),
            status: "active".into(),
            interval_seconds: Some(900),
            next_run_at_ms: None,
            expires_at_ms: 0,
            updated_at_ms: 0,
            fires: 0,
        },
        LoopRecord {
            loop_id: "l2".into(),
            session_id: first.clone(),
            profile_id: None,
            prompt: "Nightly review".into(),
            mode: "auto".into(),
            status: "paused".into(),
            interval_seconds: None,
            next_run_at_ms: None,
            expires_at_ms: 0,
            updated_at_ms: 0,
            fires: 0,
        },
    ]);
    for (name, topic) in [("tests", "Running"), ("docs", "Blocked"), ("review", "Done")] {
        let mut p = Peer::named(name);
        p.topic = Some(topic.into());
        p.origin_session_id = Some(first.clone());
        store.domains.peer.upsert(p);
    }
}

/// A35b: board 1's indexed controls (the derive takes a plain type name).
type Board1Controls = screens::board1::Controls;

#[derive(Script, ScriptHook, Widget)]
pub struct OctoscodeView {
    #[deref]
    view: View,
    #[rust]
    bridge: Arc<Mutex<Bridge>>,
    #[rust]
    runtime: Option<tokio::runtime::Runtime>,
    #[rust]
    started: bool,
    #[rust]
    sidebar_drag: Option<f64>,
    /// #32h item 1: the mounted card's tap wiring — (widget id, action id)
    /// pairs from the lowered card's wired DesignNativeButton blocks. The
    /// Event::Actions loop routes their clicks into the screens' tables
    /// (the outer loop's L4: nothing dispatched in-splash clicks — Stage C
    /// had tested the tables by calling ids directly, never by clicking).
    ///
    /// #35b item 1: renamed from `splash_taps` because it is no longer the
    /// first-run Connect card's alone — every docked card mounted into
    /// `screen_splash` publishes its taps here (setup-08/11/12 and the theme
    /// cards), and each tap is dispatched to the resolver that owns its id
    /// (`screens::taps::owner_of`).
    #[rust]
    screen_taps: Vec<(LiveId, String)>,
    /// A4 — the open board-3 dialog's taps (from `taps::wired_taps` over the
    /// mounted DSL) and its text inputs (widget id, input key).
    #[rust]
    b3_taps: Vec<(LiveId, String)>,
    #[rust]
    b3_inputs: Vec<(LiveId, String)>,
    #[rust]
    b3_refocus: Option<LiveId>,
    /// A Mac's list sheet took the keyboard from the composer: it goes back
    /// when the sheet closes.
    #[rust]
    b3_took_keys: bool,
    /// The palette's field takes the keyboard once this frame has laid it out.
    #[rust]
    palette_refocus: bool,
    /// A6 — the conversation surfaces' taps: (splash, widget id, event) for
    /// the takeover, the plan card, the Trajectory and the task detail.
    #[rust]
    cv_taps: Vec<(LiveId, LiveId, String)>,
    /// A6 — the takeover's text inputs (widget id, input key).
    #[rust]
    cv_inputs: Vec<(LiveId, String)>,
    /// #32h: the 1 Hz remount guard — sync_labels runs on EVERY Signal and
    /// the phone's transport events arrive constantly, so the first-run card
    /// was re-lowered + re-wired each time (device log: "card events: 1
    /// tap(s) wired" at 1 Hz), dropping taps mid-remount and unseating the
    /// mask. The card's only live inputs are these two copies; unchanged
    /// copies = skip the whole lower+mount.
    #[rust]
    connect_key: Option<(String, String)>,
    /// What Return answers on a Mac's first-run window: its alert's or its empty
    /// state's blue button.
    #[rust]
    first_run_default: Option<String>,
    /// The composer's + opened the file panel (a Mac's): Turn images opens with the answer.
    #[rust]
    plus_picking: bool,
    /// A Mac sheet's list still to measure (`board3::ui::RowEdge`): the frame
    /// that measures it, the lists asked about, and the frames tried.
    #[rust]
    row_edge_frame: NextFrame,
    #[rust]
    row_edge_seen: Vec<screens::board3::ui::RowEdge>,
    #[rust]
    row_edge_tries: u8,
    /// A1 — the mounted Connect card's FIELD inputs: (widget id, `input.*`
    /// event). The Event::Actions loop routes each one's typed text to its
    /// event, so the token the person types reaches the connect.
    #[rust]
    connect_inputs: Vec<(LiveId, String)>,
    /// A1 — the remembered token still to be pushed into the freshly mounted
    /// Connect card's (masked) token input.
    #[rust]
    connect_token_pending: bool,
    /// A1 — the token field's eye toggle: the person chose to SEE the token
    /// (masked by default, like the web's password field).
    #[rust]
    token_visible: bool,
    /// A1 — the conversation geometry last applied to the dock/rows.
    #[rust]
    applied_metrics: Option<ConvMetrics>,
    /// The Mac look's token generation these surfaces were lowered against
    /// (`crate::desk`): a shell's restyle changes it, and the view re-lowers.
    #[rust]
    desk_generation: Option<u64>,
    /// The header's segmented tabs: which segment the raised face is on.
    #[rust]
    desk_tab_face: Option<bool>,
    /// Only the OctoSense adapter reserves space for its shell's floating dock.
    /// Standalone windows use the full conversation height.
    #[rust]
    embedded_in_octosense: bool,
    /// Inside OctoSense: the shell's port to its own octos kernel, taken by
    /// `start` (no server to dial, no token, no pairing).
    #[rust]
    host_port: Option<octos_app_transport::host::HostPort>,
    /// A1 — how far the shell's dock reaches into the module (px), added
    /// under the composer.
    #[rust]
    dock_overlap: f64,
    /// #32h TOP: the composer text the WIDGET currently holds (changed
    /// events and our own set_text keep it current). The store draft is
    /// pushed to the widget ONLY when it differs — a real external change
    /// (send-clear, new chat, restore) — never on the typing path: baking
    /// the draft into the DSL remounted the composer every keystroke and
    /// killed the Android IME target (the device: val stuck at the first
    /// character).
    #[rust]
    composer_synced: Option<String>,
    /// The composer seats' live labels as last set in place (approval pill,
    /// model seat) — see `sync_composer_seats`.
    #[rust]
    composer_seats: Option<(String, String)>,
    /// A re-mount took the composer from someone typing: the caret to give
    /// back with the focus once the new TextInput has been drawn.
    #[rust]
    composer_refocus: Option<(makepad_widgets::text::selection::Cursor, std::time::Instant)>,
    /// The memoised per-item lowerings (a `PortalList` re-instantiates its
    /// visible rows every frame; without this the CPU re-lowers them each
    /// frame). See [`screen::Cache`].
    #[rust]
    cache: ScreenCache,
    /// Card #21b: the per-`Splash` mounted components. Each visible row's
    /// lowered DSL is evaluated in the app's VM and made the Splash's own
    /// `view` (`mount`), memoised by the widget uid so a `PortalList` that
    /// re-instantiates its rows every frame does not re-evaluate them.
    #[rust]
    mounts: ComponentMounts,
    /// A35b: board 1's mounted controls by id, indexed once per remount
    /// (`screens::board1::index_controls`), so routing a click never walks
    /// the dock per control.
    #[rust]
    board1_controls: Board1Controls,
    /// The two virtualized lists' widget uids (0 = not captured yet), so
    /// `draw_walk` can tell which `PortalList` a draw step belongs to.
    #[rust]
    thread_uid: u64,
    #[rust]
    timeline_uid: u64,
    /// Card #28e — the command palette's `PortalList` uid (0 = not captured).
    #[rust]
    palette_uid: u64,
    /// #36c — the review sheet's two body lists (file rows + the selected
    /// file's diff), captured like the palette's so `draw_walk` can tell which
    /// `PortalList` a draw step belongs to (0 = not captured yet).
    #[rust]
    review_files_uid: u64,
    #[rust]
    review_diff_uid: u64,
    /// #28e3 item 1: the window's inner width, tracked from
    /// `WindowGeomChange` (0 = no event yet — treated as wide).
    #[rust]
    window_w: f64,
    /// #31a: the <760 sidebar toggle — once the window hid the sidebar there
    /// was no way back; this flip shows it over the content (Codex-style).
    /// A3: the drawer state now lives in `screens::sidebar` (drawer.open /
    /// drawer.close); this field is kept for the env-seeded captures.
    #[rust]
    sidebar_open: bool,
    /// A5 — the open dialog's wired taps: `(widget id, action id)` pairs
    /// inside `dialog_splash` (`screens::dialog::Mounted::taps`).
    #[rust]
    dialog_taps: Vec<(LiveId, String)>,
    /// A5 — the last dialog lowering error, so a broken card logs once.
    #[rust]
    dialog_err: Option<String>,
    /// A5 — every action id a mounted dialog wired. A dialog control's
    /// `on_click` also enqueues its id on the NAV queue, whose drain only
    /// resolves Connect ids; the dialog routes these by `clicked()`, so the
    /// drain skips them (one route per click, no unhandled-noise).
    #[rust]
    dialog_events: DialogEvents,
    /// A5 — the palette width last applied (560, or the phone frame less
    /// its 12 px gutters); re-applied only when it changes.
    #[rust]
    palette_w: f64,
    /// A5 — the palette list height last applied (34 px per row, 1..6).
    #[rust]
    palette_list_h: f64,
    /// Last palette alignment and vertical margins, in window coordinates.
    #[rust]
    palette_placement: Option<(f64, f64, f64, f64)>,
    /// A3: the board-2 chrome's runtime (layout seat, menu anchor, the
    /// in-app docked screen).
    #[rust]
    chrome: ChromeRuntime,
    /// A3: the window's inner height (the settings frame's max height).
    #[rust]
    window_h: f64,
    /// A29 — the transcript's at-end state at its last two draws (a growing
    /// list alternates a growth draw and its tail correction).
    #[rust]
    tail_seen: [bool; 2],
    /// A29 — while the aside panel shows over a transcript that was following
    /// its newest row, the transcript keeps following it (the web's
    /// ResizeObserver, `use-conversation-scroll.ts:158-171`): the person's
    /// scroll travel when the hold was armed. A scroll or a press in the
    /// transcript releases it, and so does the panel going away.
    #[rust]
    tail_hold: Option<f64>,
    /// A9 — the open A9 surface's taps and text inputs (`a9_splash`).
    #[rust]
    a9_taps: Vec<(LiveId, String)>,
    #[rust]
    a9_inputs: Vec<(LiveId, String)>,
    /// A12 — the connection banner's taps (`link_splash`).
    #[rust]
    link_taps: Vec<(LiveId, String)>,
    /// A7 — fires one second after a code block's Copy, so its "Copied"
    /// label returns to "Copy" (`CodeBlock.tsx:75-79`).
    #[rust]
    code_copy_timer: Timer,
    /// A7 — the Session whose saved unsent draft was offered to the composer.
    #[rust]
    drafts_restored_for: Option<String>,
    /// A26 — the error toasts' × taps (`toast_splash`), the clock that wakes
    /// when one is due to leave, and the dock margin last applied.
    #[rust]
    toast_taps: Vec<(LiveId, String)>,
    #[rust]
    toast_timer: Timer,
    #[rust]
    toast_key: String,
    /// A30 — the peer dock's taps (`peer_dock_splash`) and its elapsed clock.
    #[rust]
    peer_dock_taps: Vec<(LiveId, String)>,
    #[rust]
    peer_dock_timer: Timer,
    #[rust]
    peer_dock_ticking: bool,
}

/// A list key's step: up, down, or (Delete, Backspace) none.
fn list_step(key: KeyCode) -> i32 {
    match key {
        KeyCode::ArrowUp => -1,
        KeyCode::ArrowDown => 1,
        _ => 0,
    }
}

/// Whether a desktop's Settings gives way to a sheet opened over it. Never on a
/// phone, where Settings is a page and what it opens stacks on it.
fn settings_covered() -> bool {
    use screens::board3::host;
    crate::desk::active()
        && (screens::settings::snapshot().stop_pending
            || screens::board1::is_open()
            || screens::dialog::current().is_some()
            || a9_host::escape_owned()
            || screens::surfaces::detail_open()
            || host::open_dialog().is_some_and(|d| d != host::Dialog::Fleet))
}

/// A sheet is up over the chat (a menu isn't one).
pub(crate) fn sheet_is_up(settings_open: bool) -> bool {
    use screens::board3::host;
    crate::desk::active()
        && (settings_open
            || screens::board1::is_open()
            || screens::dialog::current().is_some()
            || a9_host::escape_owned()
            || screens::surfaces::detail_open()
            || host::open_dialog().is_some_and(|d| !matches!(d, host::Dialog::Fleet | host::Dialog::Permission | host::Dialog::ModelMenu)))
}

impl OctoscodeView {
    fn handle_sidebar_resize(&mut self, cx: &mut Cx, event: &Event) {
        let grip = self.view.view(cx, ids!(sidebar_resize));
        if !grip.visible() {
            self.sidebar_drag = None;
            return;
        }
        match event.hits(cx, grip.area()) {
            Hit::FingerHoverIn(_) => cx.set_cursor(MouseCursor::ColResize),
            Hit::FingerHoverOut(_) if self.sidebar_drag.is_none() => {
                cx.set_cursor(MouseCursor::Default);
            }
            Hit::FingerDown(e) if e.is_primary_hit() => {
                self.sidebar_drag = Some(self.view.view(cx, ids!(threads_column)).area().rect(cx).size.x);
                cx.set_cursor(MouseCursor::ColResize);
            }
            Hit::FingerMove(e) => {
                if let Some(start) = self.sidebar_drag {
                    let width = start + e.abs.x - e.abs_start.x;
                    screens::sidebar::resize(width, self.view.area().rect(cx).size.x);
                    self.sync_chrome(cx);
                    self.view.redraw(cx);
                    cx.set_cursor(MouseCursor::ColResize);
                }
            }
            Hit::FingerUp(_) => { self.sidebar_drag = None; }
            _ => {}
        }
    }

    // #28e4 merge: the #28e2 signature (cx — the palette search field is
    // pre-filled through it) carries main's #29d error-screen seed.
    fn start(&mut self, cx: &mut Cx) {
        // A24 — the stored interface language (or the device's), before
        // anything lowers: a Chinese preference's first frame is Chinese.
        let lang = screens::a9_prefs::adopt_language();
        makepad_widgets::log!("[octoscode] a24 language at launch: {}", lang.code());
        // A19 — the one-time migration's marker, read before any connect can
        // rewrite A1's last-server (screens::remembered).
        screens::remembered::note_process_start();
        // A21 — the pre-connection bootstrap (screens::bootstrap, the web's
        // connection-bootstrap.ts): the former per-origin device memory
        // purged, the Connect card's initial values, and whether anything
        // starts on its own (only a remembered connection's restore).
        let boot = screens::bootstrap::boot();
        // A1 — the Connect card remembers the last server and ITS token
        // (credentials.rs; "Stored for this server only"). Prefilled; sent on
        // its own only by the restore below. A21: with nothing remembered,
        // the default endpoint (OCTOS_BASE_URL, else the built-in one).
        {
            let b = self.bridge.lock().unwrap();
            let mut ui = b.screens.lock().unwrap();
            ui.endpoint_error = screens::connect::endpoint_error(&boot.server);
            ui.server = boot.server.clone();
            if let Some(token) = boot.token.clone() {
                ui.token = token;
                self.connect_token_pending = true;
            }
        }
        // #29d — seed the error screen the way the host's crash boundary would
        // (`OCTOSCODE_ERROR_SEED`; the `OCTOSCODE_SYNTHETIC_TIMELINE` precedent:
        // a proof-only seed, no transport). The sample carries secrets so the
        // capture proves the redaction boundary renders.
        if std::env::var("OCTOSCODE_ERROR_SEED").is_ok() {
            crate::screens::palette::report_error(
                "Render panicked: bad connection state\n\
                 GET https://octos.example/ws?token=abc123&x=1\n\
                 Authorization: Bearer sk-test-9f8e7d6c"
                    .to_owned(),
            );
        }
        // The 2,000-entry synthetic timeline (the virtualization proof): no
        // transport at all — a store with 2,000 rows and a session, so the
        // window draws the virtualized list on its own (`/g` then shows the
        // timeline drawing ~20 items with a scroll range over 2,000).
        if let Ok(n) = std::env::var("OCTOSCODE_SYNTHETIC_TIMELINE") {
            let n: usize = n.parse().unwrap_or(2000);
            {
                let b = self.bridge.lock().unwrap();
                seed_synthetic(&b.store, n);
            }
            ::log::info!("[octoscode] synthetic timeline: {n} entries (no transport)");
            return;
        }

        // A3 — the board-2 capture seed (chrome.rs `seed_board2`): the board's
        // two workspaces, five threads, one session per status. No transport.
        if let Ok(variant) = std::env::var("OCTOSCODE_BOARD2_SEED") {
            {
                let b = self.bridge.lock().unwrap();
                chrome::seed_board2(&b.store, &variant);
                // A9 — the Activity capture seed (recorded task shapes over
                // the board's sessions; `blocked` adds a switch in flight).
                if let Ok(v) = std::env::var("OCTOSCODE_ACTIVITY_SEED") {
                    screens::activity::seed(&b.store, &v);
                }
            }
            makepad_widgets::log!("[octoscode] synthetic live: board-2 seed ({variant})");
            return;
        }
        // Card #28e — the board-4 capture seed: a LIVE-looking store so the
        // window draws the full base chrome (sidebar, conversation, panels)
        // with the board's own fixture rows. No transport.
        if std::env::var("OCTOSCODE_SYNTHETIC_LIVE").is_ok() {
            {
                let b = self.bridge.lock().unwrap();
                seed_synthetic_live(&b.store);
                // A5 — the dialogs' reference-board fixture (capture seed,
                // the `fleet::capture_store` precedent) and a dev opener.
                if std::env::var_os("OCTOSCODE_DIALOG_SEED").is_some() {
                    screens::dialog::seed_fixture(&b.store);
                }
                if let Some(d) = std::env::var("OCTOSCODE_DIALOG")
                    .ok()
                    .and_then(|v| screens::dialog::Dialog::from_id(&v))
                {
                    screens::dialog::open(d);
                }
                let mut u = b.ui.lock().unwrap();
                u.begin_turn_now("t1");
                u.end_turn_now(true);
            }
            // #28e2 item 5: the palette's search field shows the typed
            // "/mo" like board 4 frame 3.
            self.view
                .text_input(cx, &[live_id!(palette_search)])
                .set_text(cx, "/mo");
            makepad_widgets::log!("[octoscode] synthetic live: board-4 seed (no transport)");
            return;
        }
        // A11 — pairing discovery (the web's §Discovery): the remembered
        // server, probed ONCE off the UI thread when no credential is at hand;
        // a pairing-capable answer is offered on the Connect card
        // (screens/discovery.rs). Not in the capture seeds above (no card).
        // A21 — never while a restore runs (the web probes only when the tab
        // is not restoring, `ConnectionGate.tsx:247-252`).
        // In a shell with a port to its own kernel (OctoSense), the port is
        // the connection: nothing to discover, pair, migrate or remember.
        // TEST-ONLY (`OCTOSCODE_NO_PORT`): a shell's window that behaves as a bare
        // one, so the walks' fixtures and the Connect card can be driven in it.
        if std::env::var_os("OCTOSCODE_NO_PORT").is_some() {
            self.host_port = None;
            self.embedded_in_octosense = false;
        }
        let host_port = self.host_port.take();
        if host_port.is_none() && !matches!(boot.auto, screens::bootstrap::AutoStart::Restore { .. }) {
            let _ = screens::discovery::start_once();
        }
        // Card #28e item 6 (board 4 frame 4): the first-run frame needs NO
        // connection, so `is_live()` stays false and the window shows only the
        // centered 480 px card. `OCTOSCODE_NO_CONNECT`/`OCTOSCODE_FIRST_RUN`
        // gate the transport off for that capture.
        if std::env::var("OCTOSCODE_NO_CONNECT").is_ok()
            || std::env::var("OCTOSCODE_FIRST_RUN").is_ok()
        {
            ::log::info!("[octoscode] first-run: no transport (board 4 frame 4)");
            return;
        }
        // A20 — a saved conversation link handed over at launch (the web's
        // `?s=` address): offered on its panel once the launch settled. A21:
        // for the server this launch dials, else the Connect card's (a
        // Connect pressed later runs the same launch, then offers it).
        let link_server = match &boot.auto {
            _ if host_port.is_some() => crate::flow::HOST_ORIGIN.to_owned(),
            screens::bootstrap::AutoStart::Restore { server, .. }
            | screens::bootstrap::AutoStart::Harness { server, .. } => server.clone(),
            screens::bootstrap::AutoStart::None => boot.server.clone(),
        };
        screens::saved_link::take_launch_link(&link_server);
        // A21 — the runtime exists whether or not anything dials now: the
        // Connect card's Connect (and a pairing link) run on it.
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                ::log::error!("octoscode: runtime: {e}");
                return;
            }
        };
        // A21 — dial only for the web's `restore` (a remembered connection)
        // or the TEST-ONLY harness start (OCTOS_BASE_URL + OCTOS_BEARER /
        // OCTOS_PROFILE_ID); otherwise the Connect card waits for Connect
        // (`autoStartKind` null — no socket at all).
        let (base, bearer) = match boot.auto {
            _ if host_port.is_some() => (crate::flow::HOST_ORIGIN.to_owned(), String::new()),
            screens::bootstrap::AutoStart::Restore { server, token }
            | screens::bootstrap::AutoStart::Harness { server, token } => (server, token),
            screens::bootstrap::AutoStart::None => {
                self.runtime = Some(runtime);
                makepad_widgets::log!("[octoscode] bootstrap: no auto-start — the Connect card waits for Connect");
                for work in screens::board1::launch_link() {
                    self.perform_board1_work(cx, work);
                }
                return;
            }
        };
        // A19 — the web's launch: a fresh connection carries NO profile id
        // (`connection-bootstrap.ts:21`) and `launch/resolve` decides; a
        // remembered open is restored; OCTOS_PROFILE_ID is a dev/test
        // override only (screens::launch::Start).
        let start = screens::launch::plan(&base);
        // The workspace cwd the web passes to `session/open` (`session-defaults.ts:5-7`).
        let cwd = std::env::var("OCTOS_WORKSPACE_CWD").ok();
        // A19b — the one-time migration's profile is resolved BEFORE the
        // socket, so the connection carries it (Core finds `<profile>:main`'s
        // history only through the connection's profile). Bounded: once per
        // server, after an upgrade; unresolved, the migration resolves later.
        let start = if start == screens::launch::Start::Migrate && host_port.is_none() {
            runtime
                .block_on(async {
                    tokio::time::timeout(
                        std::time::Duration::from_secs(5),
                        screens::launch::resolve_migration(&base, start.clone()),
                    )
                    .await
                })
                .unwrap_or(start)
        } else {
            start
        };
        // Over a shell's port the session's profile is the person's
        // assistant's (`_main`): the shell allows no other.
        let profile = if host_port.is_some() { "_main".to_owned() } else { start.profile() };

        let connected = {
            let _guard = runtime.enter();
            let waker: Arc<dyn Fn() + Send + Sync> = Arc::new(|| SignalToUI::set_ui_signal());
            match host_port {
                Some(port) => Conversation::connect_host(port, &profile, cwd.clone(), Some(waker)),
                None => Conversation::connect(&base, &bearer, &profile, cwd.clone(), Some(waker)),
            }
        };

        let (conv, mut evt_rx) = match connected {
            Ok(pair) => pair,
            Err(e) => {
                ::log::error!("octoscode: connect: {e}");
                return;
            }
        };
        screens::recents::set_connected_endpoint(&base);
        let conv = Arc::new(conv);
        // A7: the turn controller starts queued prompts on the runtime.
        conv.attach();
        // A19 — committed opens are remembered (never the dev/test override's).
        conv.remember_opens(start.remembers());

        {
            let mut b = self.bridge.lock().unwrap();
            b.store = conv.store.clone();
            b.ui = conv.ui();
            b.conv = Some(conv.clone());
            // A12 — the Connect card (after a give-up or a Disconnect) shows
            // the server in USE, never the authored default: pressing
            // Connect there must dial this same server.
            // A11 — but a launch default is not "in use" until it answers:
            // while a REMEMBERED server differs from it, the card keeps the
            // remembered one (the web's durable endpoint; walk row 113 dialed
            // the dead default). `pin_server_in_use` names this base once the
            // link has been live.
            if crate::credentials::last_server().map_or(true, |r| r == base) {
                let mut ui = b.screens.lock().unwrap();
                ui.endpoint_error = screens::connect::endpoint_error(&base);
                ui.server = base.clone();
            }
        }
        // #31e — the keyboard-decision seed, AFTER the bridge swap: connect
        // REPLACES `b.store` with the Conversation's own store above, so a
        // pre-connect seed landed on a store the shell then threw away (the
        // Y/S/N gate read oldest=None while the seed line printed — the swap
        // was the break). Still WITH transport: the receipts need the wire.
        if std::env::var("OCTOSCODE_APPROVAL_SEED").is_ok() {
            seed_approvals(&conv.store);
            makepad_widgets::log!("[octoscode] approval seed: 3 pending cards");
        }
        // Entry #29c: the stage-C screens fold their three profile reads once
        // at startup, behind the temporary-mount flag (until #28e's shell).
        if std::env::var_os("OCTOSCODE_STAGE_C_SCREENS").is_some() {
            let drv = conv.clone();
            runtime.spawn(async move {
                match screens::models::refresh(&drv, &drv.store).await {
                    Ok(n) => makepad_widgets::log!("[octoscode] screens: {n} profile reads folded"),
                    Err(e) => makepad_widgets::log!("[octoscode] screens refresh: {e}"),
                }
                match screens::fleet::refresh(&drv, &drv.store).await {
                    Ok(n) => makepad_widgets::log!("[octoscode] fleet: {n} fleet reads folded"),
                    Err(e) => makepad_widgets::log!("[octoscode] fleet refresh: {e}"),
                }
                SignalToUI::set_ui_signal();
            });
        }

        // Drive the conversation: the event drain, then (its own task) the
        // connect-time launch. The drain is a task of its own: a restore
        // waits on the open's answer, which the drain folds.
        let drv = conv.clone();
        runtime.spawn(async move {
            while let Some(evt) = evt_rx.recv().await {
                // #29c: the screens' occupancy window folds from the
                // token_cost_update progress payloads (workspace-events.ts:6-10).
                screens::models::note_transport_event(&evt);
                screens::review::note_transport_event(&evt);
                // A5 — loop/monitor/goal notifications keep the autonomy
                // dialogs' cache current (the web store's applyNotification).
                screens::autonomy::note_transport_event(&evt);
                // A10 — peer/staged + peer/closed drive the peer manager.
                screens::peers::note_transport_event(&drv, &evt);
                let e = drv.on_event(evt);
                if matches!(&e, crate::flow::FlowEvent::WorkspaceOpened(_)) {
                    let resource_conv = drv.clone();
                    tokio::spawn(async move {
                        let inventory_open = screens::board3::host::state().open == Some(screens::board3::host::Dialog::Inventory);
                        if inventory_open { let _ = screens::board3::inventory::load(&resource_conv).await; }
                        let _ = screens::models::refresh(&resource_conv, &resource_conv.store).await;
                        let memory_ticket = {
                            let mut state = screens::board3::host::state();
                            if state.open == Some(screens::board3::host::Dialog::Memory) {
                                state.mem.ticket += 1;
                                state.mem.loading = true;
                                Some(state.mem.ticket)
                            } else { None }
                        };
                        if let Some(ticket) = memory_ticket { let _ = screens::board3::memory::load_overview(&resource_conv, ticket).await; }
                        SignalToUI::set_ui_signal();
                    });
                }
                ::log::debug!("[octoscode] {e:?}");
                SignalToUI::set_ui_signal();
            }
        });
        // A19 — no profile is created at start any more: the web never
        // creates one outside its onboarding panel (`onboarding-submission.ts:59`,
        // its only `profile/local/create`); the #32h auto-create minted a stray
        // `octoscode-<pid>` per launch and hid `no_profile` from the panel.
        let st = conv.clone();
        runtime.spawn(async move {
            let r = screens::launch::startup(&st, start, cwd).await;
            makepad_widgets::log!("[octoscode] startup: {r:?}");
            // A20 — the pending saved link's panel (row 247).
            screens::saved_link::offer(&st.store);
            SignalToUI::set_ui_signal();
        });

        self.runtime = Some(runtime);
        // #A2: a pairing link handed over at launch (`OCTOS_PAIRING_LINK`,
        // the native analog of the web's `?octos=&pair=` address) is read
        // once and exchanged at once — no form, no token box (walk 108).
        for work in screens::board1::launch_link() {
            self.perform_board1_work(cx, work);
        }
    }

    /// Run one binding action with the item index that emitted it (card #21 §3).
    /// The mapping is the pure [`actions::resolve`]; this only performs the
    /// resulting effect (off the UI thread).
    ///
    /// `cx` is needed for exactly one thing: the clipboard. Both copy actions
    /// (`answer.copy`, `error.copy_diagnostics`) resolve to an effect carrying
    /// the text, and the platform clipboard is only reachable through
    /// `Cx::copy_to_clipboard` (makepad `platform/src/cx_api.rs:1629`) — it is
    /// the host's, not the module's, so the write must happen here rather than
    /// inside a resolver. #35d.
    fn perform_action(&mut self, cx: &mut Cx, action: &str, index: usize) {
        // A9: the fatal boundary's test seam (inert unless OCTOSCODE_PANIC_PROBE).
        screens::a9_boundary::probe_action(action);
        // A Mac's Settings: the Model button opens its menu under it, over Settings.
        if action == "settings.model.menu" {
            let origin = self.view.area().rect(cx).pos;
            let r = self.view.widget(cx, ids!(set_model)).area().rect(cx);
            if r.size.x > 0.0 {
                let anchor = screens::board3::seats::Anchor { x: r.pos.x - origin.x, y: r.pos.y - origin.y, w: r.size.x, h: r.size.y };
                let out = screens::board3::host::open_settings_model(anchor);
                self.board3_outcome(cx, out);
                self.sync_labels(cx);
            }
            return;
        }
        // A desktop's Model menu opens under its field, where the form scrolled it.
        if action == "b3.fleet.lane.toggle" && crate::desk::active() {
            let origin = self.view.area().rect(cx).pos;
            let r = self.view.widget(cx, &[live_id!(board3_splash), live_id!(b3_fleet_model)]).area().rect(cx);
            screens::board3::host::set_fleet_anchor((r.size.x > 0.0).then(|| screens::board3::seats::Anchor {
                x: r.pos.x - origin.x,
                y: r.pos.y - origin.y,
                w: r.size.x,
                h: r.size.y,
            }));
        }
        // The onboarding pop-up follows the field at its current scroll position.
        if crate::desk::active() && matches!(action, "b3.onb.select.provider" | "b3.onb.select.model" | "b3.onb.select.route") {
            let name = action.rsplit('.').next().unwrap_or_default();
            let field = LiveId::from_str(&format!("b3_onb_{name}_field"));
            let origin = self.view.area().rect(cx).pos;
            let r = self.view.widget(cx, &[live_id!(board3_splash), field]).area().rect(cx);
            screens::onboarding::set_menu_anchor((r.size.x > 0.0).then(|| screens::board3::seats::Anchor {
                x: r.pos.x - origin.x,
                y: r.pos.y - origin.y,
                w: r.size.x,
                h: r.size.y,
            }));
        }
        // A Mac's sidebar: choosing a thread or a new one leaves the Fleet pane.
        if crate::desk::fleet_is_selected() && matches!(action, "session.open" | "new_chat") {
            screens::board3::host::close();
        }
        // A shell's window whose port to its kernel closed asks for a new one
        // and runs the launch again on it.
        #[cfg(feature = "octosense-module")]
        {
            if action == "host.retry" {
                makepad_widgets::log!("[octoscode] connection: trying again");
                self.host_port = Some(octosense::open_port(cx));
                if let Some(old) = self.runtime.take() {
                    old.shutdown_background();
                }
                self.started = false;
                self.view.redraw(cx);
                return;
            }
            // Couldn't Connect's Close: the window goes, as its close button would.
            if action == "host.close" {
                makepad_widgets::log!("[octoscode] connection: closing the window");
                cx.widget_action(self.widget_uid(), makepad_wm_api::WmRequest::Close);
                return;
            }
            // The shell's window manager opens it, as it would for a process asking.
            if action == "host.providers" {
                let request = makepad_wm_api::WmRequest::Launch { app: "ai-providers".to_owned(), args: Vec::new() };
                cx.widget_action(self.widget_uid(), request);
                return;
            }
        }
        // #A2: board 1's ids (pairing, the provider editor, the picker, the
        // folder browser and their openers) have one owner, ahead of every
        // other table and of the connection guard — pairing runs BEFORE a
        // connection exists.
        if screens::board1::owns(action) {
            self.perform_board1(cx, action, None);
            return;
        }
        // A9 — the A9 surfaces' ids (Activity: open/close/filter/row) have
        // one owner here; the palette's `/activity` row runs `activity.open`.
        if a9_host::routes(action) {
            self.perform_a9(cx, action, index);
            return;
        }
        // A26 — the error toasts' × (`toast.dismiss#<id>`).
        if screens::toasts::routes(action) {
            self.perform_toast(cx, action, index);
            return;
        }
        // A30 — the sidebar peer dock's ids (`pd.*`: fold, focus, and the
        // threaded approval's Approve once / Deny / Stop / Approve for
        // session, each bound to the slot it was drawn for).
        if screens::peer_dock::routes(action) {
            self.perform_peer_dock(cx, action, index);
            return;
        }
        // A12 — the connection banner's ids (Retry now / Disconnect /
        // Dismiss) have one owner.
        if screens::reconnect::routes(action) {
            self.perform_link(cx, action);
            return;
        }
        // A12 — while a retained connection is down, an action that needs the
        // wire is refused HONESTLY (the banner says so; the composer keeps its
        // text) instead of parking in a dead socket's queue.
        if self.refuse_offline(cx, action) {
            return;
        }
        // A5 — the dialog host's own ids (open / close / the on-open loads)
        // route first; no other table owns them (one-owner rule).
        if screens::dialog::is_action(action) {
            self.perform_dialog(cx, action);
            return;
        }
        // A4 — the native board-3 surfaces own every `b3.*` id (one owner):
        // UI-local first (no connection needed to switch a tab or close),
        // then the job/clipboard the action asked for.
        if screens::board3::host::routes(action) {
            let store = { self.bridge.lock().unwrap().store.clone() };
            let outcome = screens::board3::host::perform(action, index, &store);
            makepad_widgets::log!("[octoscode] board3 action {action} #{index} -> {outcome:?}");
            // A10 — a form submit takes the focus from its field, so the
            // remount that settles it does not hand the focus (and a phone's
            // on-screen keyboard) back to the rebuilt input.
            if screens::board3::host::take_blur() {
                cx.set_key_focus(Area::Empty);
            }
            self.board3_outcome(cx, outcome);
            return;
        }
        // A8 — the header's "Copy as Markdown": one read of the canonical
        // history per click (disabled while copying), the markdown to the
        // clipboard on the UI thread (sync_board3), the phase on the pill.
        if screens::copy_button::owns(action) {
            let (store, conv) = {
                let b = self.bridge.lock().unwrap();
                (b.store.clone(), b.conv.clone())
            };
            let session = store.active_session().unwrap_or_default();
            if let (Some(rt), Some(conv)) = (self.runtime.as_ref(), conv) {
                if let Some(req) = screens::copy_button::begin(&session) {
                    makepad_widgets::log!("[octoscode] copy as markdown: {session}");
                    rt.spawn(async move {
                        let phase = screens::copy_button::run(req, &conv).await;
                        makepad_widgets::log!("[octoscode] copy as markdown -> {phase:?}");
                        screens::copy_button::wake_after_result().await;
                    });
                }
            }
            self.sync_labels(cx);
            return;
        }
        // A6 — the conversation surfaces own every `cv.*` id (the takeovers,
        // the plan card, the Trajectory, the task detail, the fold bar).
        if screens::surfaces::routes(action) {
            let (store, ui) = {
                let b = self.bridge.lock().unwrap();
                (b.store.clone(), b.ui.clone())
            };
            let outcome = screens::surfaces::perform(action, index, &store, &ui);
            makepad_widgets::log!("[octoscode] surfaces action {action} #{index} -> {outcome:?}");
            self.surfaces_outcome(cx, outcome);
            return;
        }
        // A1: sending re-follows the latest turn, like the web's
        // `jumpToLatest` (use-conversation-scroll.ts:85-96). `auto_tail` only
        // follows while the list already sits at its end, so after the person
        // had scrolled up to read, their new prompt and its answer streamed
        // in below the viewport (measured in the A1 capture session).
        if action == bindings::ACTION_SUBMIT {
            self.follow_latest(cx);
        }
        // #30b: board-3 autonomy actions route through their own table first
        // (one-owner rule); no other router sees these ids. `goal.set` /
        // `monitor.create` carry the composer draft as their entry text.
        if screens::autonomy::is_action(action) {
            let (store, ui, conv) = {
                let b = self.bridge.lock().unwrap();
                (b.store.clone(), b.ui.clone(), b.conv.clone())
            };
            let value = ui.lock().unwrap().draft();
            let effect = {
                let ctx = bindings::Ctx::new(&store, &ui);
                screens::autonomy::resolve(action, index, Some(&value), &ctx)
            };
            if let screens::autonomy::Effect::Unhandled(id) = &effect {
                ::log::warn!("octoscode: unhandled autonomy action {id:?}");
                // A5 — an open dialog tells the user why the click did not run.
                if let Some(text) = screens::dialog::notice_for_refusal(id) {
                    makepad_widgets::log!("[octoscode] dialog notice: {id}");
                    screens::dialog::set_notice(text);
                }
                return;
            }
            screens::dialog::clear_notice();
            // A5 — an entry-text create consumed the composer draft (the web
            // resets its create form once the request is sent).
            let consumed = matches!(
                effect,
                screens::autonomy::Effect::LoopCreate { .. }
                    | screens::autonomy::Effect::SetGoal { .. }
                    | screens::autonomy::Effect::MonitorCreate { .. }
            );
            if let (Some(rt), Some(conv)) = (self.runtime.as_ref(), conv) {
                screens::autonomy::spawn(effect, rt, conv);
                if consumed {
                    ui.lock().unwrap().set_draft_inner(String::new());
                    self.sync_labels(cx);
                }
            }
            return;
        }
        // #30c: board-3 (Fleet/Tasks) actions route through the screens table
        // first; the conversation router never sees them (one-owner rule).
        if screens::fleet::is_action(action) {
            let (store, ui, conv) = {
                let b = self.bridge.lock().unwrap();
                (b.store.clone(), b.ui.clone(), b.conv.clone())
            };
            let effect = {
                let ctx = bindings::Ctx::new(&store, &ui);
                screens::fleet::resolve(action, index, &ctx)
            };
            if let screens::fleet::Effect::Unhandled(id) = &effect {
                ::log::warn!("octoscode: unhandled screen action {id:?}");
                return;
            }
            if let (Some(rt), Some(conv)) = (self.runtime.as_ref(), conv) {
                screens::fleet::spawn(effect, rt, &conv, &ui, &store);
            }
            return;
        }
        // #29b: board-2 (setup screens 04/05/06) actions route through the
        // screens table first; the conversation router never sees them.
        if screens::workspace::is_action(action) {
            let (store, ui, conv) = {
                let b = self.bridge.lock().unwrap();
                (b.store.clone(), b.ui.clone(), b.conv.clone())
            };
            let effect = {
                let ctx = bindings::Ctx::new(&store, &ui);
                screens::workspace::resolve(action, index, &ctx)
            };
            if let screens::workspace::Effect::Unhandled(id) = &effect {
                ::log::warn!("octoscode: unhandled screen action {id:?}");
                return;
            }
            if let screens::workspace::Effect::CopyDiagnostics = &effect {
                // #40b — the click audit's last dead row: this click was a
                // silent no-op ("UI-local"). The fork exposes no clipboard
                // API in reach, so the copy emits the store's diagnostics
                // summary on the route log — the observable, honest payload
                // (the same `[octoscode] route ... ->` channel every routed
                // action reports through; the audit's ACTION_LOG watches it).
                let total = store.diagnostics.total();
                let methods = store.diagnostics.methods();
                ::log::info!(
                    "[octoscode] route error.copy_diagnostics -> {total} notifications across {} methods: {}",
                    methods.len(),
                    methods.join(", ")
                );
                return;
            }
            if matches!(effect, screens::workspace::Effect::Close) {
                return; // UI-local: the error card closes itself
            }
            if let (Some(rt), Some(conv)) = (self.runtime.as_ref(), conv) {
                screens::workspace::spawn(effect, rt, conv);
            }
            return;
        }
        // A3 / #D2b: board 2's Settings half (screens 6-12). The native chrome
        // and the Stage B cards dispatch the SAME ids; ONE owner
        // (`screens::settings`). The RPC ids (server/shutdown behind the
        // confirm gate, permission/profile/set) go through the production
        // client; the rest apply locally, as the web keeps them.
        if screens::settings::owns(action) {
            makepad_widgets::log!("[octoscode] settings action: {action}");
            let (store, ui, conv) = {
                let b = self.bridge.lock().unwrap();
                (b.store.clone(), b.ui.clone(), b.conv.clone())
            };
            use screens::settings::UiEffect;
            match screens::settings::apply_ui(action) {
                UiEffect::None => {}
                UiEffect::Open => {
                    if let Ok(mut u) = ui.lock() {
                        if !u.settings_open() {
                            u.toggle_settings();
                        }
                    }
                }
                UiEffect::Close => {
                    if let Ok(mut u) = ui.lock() {
                        if u.settings_open() {
                            u.toggle_settings();
                        }
                    }
                }
                UiEffect::Thinking(t) => screens::settings::set_thinking(&store, t),
                UiEffect::Send => {
                    if screens::settings::action_params(action, &store).is_none() {
                        if action == "settings.model.next" {
                            // One configured model: nothing to switch to.
                            makepad_widgets::log!("[octoscode] settings: no other model to select");
                        } else {
                            // Unadvertised (no server/shutdown) or no session:
                            // fail closed, visibly — never a silent no-op.
                            screens::settings::note_failed(action, "not offered by this server");
                        }
                    } else if let (Some(rt), Some(conv)) = (self.runtime.as_ref(), conv) {
                        let action = action.to_owned();
                        let next_model = screens::settings::next_model(&store).map(|m| m.model);
                        rt.spawn(async move {
                            match screens::settings::perform(&conv, &action, &store).await {
                                Ok(_) => {
                                    screens::settings::note_sent(&action);
                                    if let (true, Some(m)) = (action == "settings.model.next", next_model) {
                                        screens::settings::mark_model_selected(&store, &m);
                                    }
                                    makepad_widgets::log!("[octoscode] settings sent: {action}");
                                    if action == "server.stop.confirm" {
                                        // The web disconnects on purpose after a
                                        // confirmed stop (App.tsx onStopServer):
                                        // the window returns to the connect card.
                                        store.set_connection("Offline".to_owned(), false);
                                    }
                                }
                                Err(e) => {
                                    makepad_widgets::log!("[octoscode] settings {action}: {e}");
                                    screens::settings::note_failed(&action, &e);
                                }
                            }
                            SignalToUI::set_ui_signal();
                        });
                    } else {
                        screens::settings::note_failed(action, "not connected");
                    }
                }
                // A25 — the Desktop notifications row (asks the OS; the
                // answer arrives as an action, `attention::handle_actions`).
                UiEffect::NotificationsToggle => attention::toggle(cx),
                UiEffect::TakeOver => {
                    // Board 12: claim the session's driver seat — the
                    // external-driver seat API (`session/driver/acquire`,
                    // web external-driver.ts:727-758; CAS on the revision the
                    // last `session/driver/get` reported). The server decides;
                    // a refusal leaves the banner up and is logged.
                    // A7 (§5.2 case 3): Take over is the web's Resume chat —
                    // acquire → release(next: internal) with that proof →
                    // send the composer's draft once (`resume_chat`).
                    if let (Some(rt), Some(conv)) = (self.runtime.as_ref(), conv) {
                        // A22 audit — the banner of the Session it was tapped in.
                        let session = conv.session_id();
                        rt.spawn(async move {
                            conv.resume_chat_in(&session).await;
                            SignalToUI::set_ui_signal();
                        });
                    }
                }
            }
            return;
        }
        // #D2a: board 2's sidebar half (screens 1-5 — grouped tree, statuses,
        // search, collapsed rail, compact drawer) owns its 13 card events. They
        // route through the sidebar table FIRST (one-owner rule); the
        // conversation router never sees them. `session.open` / `new_chat` /
        // `workspace.new_chat_here` are the only ones that touch the transport,
        // and they reuse the router's OWN production ids (`thread.open`,
        // `session.new` — actions.rs:64/71) rather than minting a session here.
        if screens::sidebar::is_action(action) {
            let (store, ui) = {
                let b = self.bridge.lock().unwrap();
                (b.store.clone(), b.ui.clone())
            };
            let effect = {
                let ctx = bindings::Ctx::new(&store, &ui);
                screens::sidebar::resolve(action, index, &ctx)
            };
            match effect {
                screens::sidebar::Effect::Unhandled(id) => {
                    ::log::warn!("octoscode: unhandled sidebar action {id:?}");
                    return;
                }
                // UI-local halves are already applied inside resolve.
                screens::sidebar::Effect::Applied => {
                    makepad_widgets::log!("[octoscode] sidebar action: {action}");
                    return;
                }
                screens::sidebar::Effect::NewChat => {
                    makepad_widgets::log!("[octoscode] sidebar action: {action}");
                    self.perform_action(cx, bindings::ACTION_NEW_CHAT, 0);
                    return;
                }
                screens::sidebar::Effect::OpenSession { index } => {
                    makepad_widgets::log!("[octoscode] sidebar action: {action} row {index}");
                    self.perform_action(cx, "thread.open", index);
                    return;
                }
                screens::sidebar::Effect::NewChatInWorkspace { workspace, path } => {
                    // #D2a: uniform observability — this IS a handled sidebar
                    // action, so it emits the same "sidebar action:" line.
                    makepad_widgets::log!(
                        "[octoscode] sidebar action: {action} -> {workspace} ({})",
                        path.as_deref().unwrap_or("server default cwd")
                    );
                    // A3: the web's "New session in {workspace}" opens the
                    // session WITH that workspace's cwd (session/open { cwd },
                    // session-defaults.ts:5-7) — the same `new_chat` path the
                    // router's `session.new` takes, scoped by the group's path.
                    let conv = { self.bridge.lock().unwrap().conv.clone() };
                    // #19 — this workspace's active chat is still empty: it
                    // stays, focused. Another workspace's gets a new chat.
                    if let Some(id) = conv
                        .as_ref()
                        .and_then(|c| c.empty_chat_to_keep(flow::NewChatScope::Workspace(path.as_deref())))
                    {
                        makepad_widgets::log!("[octoscode] new chat in {workspace}: kept the empty chat {id}");
                        self.focus_composer(cx);
                        return;
                    }
                    // A Mac's alert offers to start this same one again.
                    let retry = screens::start_alert::Retry::InWorkspace { workspace: workspace.clone(), path: path.clone() };
                    if let (Some(rt), Some(conv)) = (self.runtime.as_ref(), conv) {
                        rt.spawn(async move {
                            // A8 — a workspace launch resolves first when advertised.
                            let r = match path {
                                Some(cwd) => match screens::launch::create(&conv, cwd).await {
                                    screens::launch::Launched::Opened(id) => Ok(id),
                                    screens::launch::Launched::Failed(e) => Err(e),
                                    other => Ok(format!("{other:?}")),
                                },
                                None => conv.new_chat(None).await,
                            };
                            match r {
                                Ok(id) => ::log::info!("octoscode: new chat in {workspace}: {id}"),
                                Err(e) => {
                                    makepad_widgets::log!("[octoscode] new chat dropped: {e}");
                                    // A26: no longer only the log (a Mac: the alert).
                                    screens::start_alert::failed(&e.to_string(), retry);
                                }
                            }
                            SignalToUI::set_ui_signal();
                        });
                    }
                    return;
                }
                screens::sidebar::Effect::AddWorkspace => {
                    // The host docks the folder browser (sync_labels consumes
                    // `sidebar::take_add_request`).
                    makepad_widgets::log!("[octoscode] sidebar action: {action}");
                    return;
                }
                screens::sidebar::Effect::DeleteSession { id } => {
                    makepad_widgets::log!("[octoscode] sidebar action: {action} -> {id}");
                    // #18 — Session history's own `session/delete` path: the
                    // row goes on success, a failure keeps it and says why.
                    let conv = { self.bridge.lock().unwrap().conv.clone() };
                    match (self.runtime.as_ref(), conv) {
                        (Some(rt), Some(conv)) => {
                            rt.spawn(async move {
                                let r = screens::board3::switcher::delete_session(&conv, &id).await;
                                screens::sidebar::delete_finished(&id, r);
                                SignalToUI::set_ui_signal();
                            });
                        }
                        _ => screens::sidebar::delete_finished(&id, Err("not connected".into())),
                    }
                    return;
                }
            }
        }
        // #30a: the board-3 review screens' ids route through their own table
        // first (one-owner rule); the conversation router never sees them.
        if screens::review::is_action(action) {
            // A10 — Start reads the dialog's "Review instructions" field.
            if action == "review.start" {
                let typed = self
                    .view
                    .text_input(cx, &[LiveId::from_str(screens::dialog::REVIEW_PROMPT_INPUT)])
                    .text();
                screens::review::set_prompt(&typed);
            }
            let (store, ui, conv) = {
                let b = self.bridge.lock().unwrap();
                (b.store.clone(), b.ui.clone(), b.conv.clone())
            };
            let effect = {
                let ctx = bindings::Ctx::new(&store, &ui);
                screens::review::resolve(action, index, &ctx)
            };
            if let screens::review::Effect::Unhandled(id) = &effect {
                ::log::warn!("octoscode: unhandled screen action {id:?}");
                return;
            }
            if let (Some(rt), Some(conv)) = (self.runtime.as_ref(), conv) {
                screens::review::spawn(effect, rt, conv);
            }
            return;
        }
        // #29a: the board-2 screens' own ids are not conversation actions, so
        // they route to the screens' table FIRST — the conversation router
        // must never see them (the one-owner rule, LESSONS).
        if screens::connect::is_action(action) {
            self.perform_screen_action(action, None);
            return;
        }
        // #30d: board-3 (autonomy-08/09/10) actions route through the screens
        // table first; the conversation router never sees them (one-owner).
        if screens::sessions::is_action(action) {
            let (store, ui, conv) = {
                let b = self.bridge.lock().unwrap();
                (b.store.clone(), b.ui.clone(), b.conv.clone())
            };
            let effect = {
                let ctx = bindings::Ctx::new(&store, &ui);
                screens::sessions::resolve(action, index, &ctx)
            };
            if let screens::sessions::Effect::Unhandled(id) = &effect {
                ::log::warn!("octoscode: unhandled screen action {id:?}");
                return;
            }
            // UI-local effects (stage/cancel/remove/dismiss) were already
            // applied inside resolve; only the protocol effects spawn.
            if matches!(
                effect,
                screens::sessions::Effect::ResumeStage(_)
                    | screens::sessions::Effect::ResumeCancel
                    | screens::sessions::Effect::AttachmentRemove(_)
                    | screens::sessions::Effect::AsideDismiss
                    | screens::sessions::Effect::AsideToggle
            ) {
                return;
            }
            if let (Some(rt), Some(conv)) = (self.runtime.as_ref(), conv) {
                screens::sessions::spawn(effect, rt, conv);
            }
            return;
        }
        // #30e — the theme preference's own action id (one-owner rule): the
        // sidebar's single theme button cycles system -> dark -> light ->
        // system (use-theme.ts:44-49) and re-resolves the mounted card set
        // app-wide. UI-local: no protocol method carries a display theme
        // (parity row preferences/g-timeline, model.ts:1 — browser storage).
        if screens::theme::is_action(action) {
            let (store, ui) = {
                let b = self.bridge.lock().unwrap();
                (b.store.clone(), b.ui.clone())
            };
            let effect = {
                let ctx = bindings::Ctx::new(&store, &ui);
                screens::theme::resolve(action, index, &ctx)
            };
            match effect {
                screens::theme::Effect::Cycle { preference, resolved } => {
                    ::log::info!(
                        "octoscode: theme -> {preference} (resolves {resolved}); \
                         the next mount lowers the {resolved} card set"
                    );
                    // A26: the web saves the choice at once (`use-theme.ts:
                    // 35-42`) and the whole app follows it live.
                    screens::theme::select(&preference);
                    screens::a9_prefs::set_palette(&preference);
                    screens::a9_prefs::save();
                    makepad_widgets::log!("[octoscode] theme -> {preference}");
                    self.retheme(cx);
                }
                screens::theme::Effect::Unhandled(id) => {
                    ::log::warn!("octoscode: unhandled screen action {id:?}");
                }
            }
            return;
        }
        let (store, ui, conv) = {
            let b = self.bridge.lock().unwrap();
            (b.store.clone(), b.ui.clone(), b.conv.clone())
        };
        let effect = {
            let ctx = bindings::Ctx::new(&store, &ui);
            actions::resolve(action, index, &ctx)
        };
        // UI-local effects need no runtime/transport.
        match &effect {
            actions::Effect::ToggleTool(key) => {
                let _ = ui.lock().map(|mut u| u.toggle_expanded(key));
                return;
            }
            // Card #28e — board-4 chrome toggles. Flip the FlowUi flag; the
            // next `sync_labels` moves it onto the view (`set_visible`).
            // A10 — the header's Review entry (and its shortcut) is the
            // web's DiffReviewDialog: a board-3 modal over the latest
            // announced preview, with the web's loading / error / empty
            // states (the old docked sheet had none and sat under the
            // session title).
            actions::Effect::UiChrome(actions::UiChrome::ReviewToggle) => {
                self.toggle_diff_review(cx);
                return;
            }
            actions::Effect::UiChrome(which) => {
                if let Ok(mut u) = ui.lock() {
                    match which {
                        actions::UiChrome::ReviewToggle => {}
                        actions::UiChrome::SettingsToggle => {
                            u.toggle_settings();
                        }
                        actions::UiChrome::PaletteToggle => {
                            u.toggle_palette();
                        }
                    }
                }
                return;
            }
            // A5 — an id the conversation router does not know is NOT dead
            // when a screen module owns it: the research/board3/history/
            // media/peers/transcript/models/provider/browser arms below run
            // after this match, so returning here for them made every one of
            // those tables unreachable from a click (measured: the Models
            // dialog's `models.test_route` click never reached the wire).
            actions::Effect::Unhandled(id) if !screen_owned(action) => {
                ::log::warn!("octoscode: unhandled action id {id:?}");
                return;
            }
            // #29d — UI-local screen effects (resolve already applied them):
            // selection/query feed, and the report copy.
            // #35d: `CopyReport` is the ONE effect that still had work to do —
            // `resolve` builds the report and flips `copy_state`, but the text
            // was then DISCARDED here, so the control flipped state and never
            // copied anything. The web's handler writes it
            // (FatalErrorBoundary.tsx:44-50, `navigator.clipboard.writeText`)
            // and only then reports "Copied"/"Copy failed". The clipboard is the
            // HOST's, so the write happens here with the `cx` this arm now has.
            actions::Effect::Screen(
                crate::screens::palette::Effect::Move(_)
                | crate::screens::palette::Effect::QuerySet,
            ) => return,
            actions::Effect::Screen(
                crate::screens::palette::Effect::CopyReport(report),
            ) => {
                if report.is_empty() {
                    // resolve already set copy_state="failed" (palette.rs:286).
                    makepad_widgets::log!("[octoscode] copy diagnostics: empty report, nothing copied");
                    return;
                }
                cx.copy_to_clipboard(report);
                makepad_widgets::log!(
                    "[octoscode] copy diagnostics: {} bytes to clipboard",
                    report.len()
                );
                return;
            }
            _ => {}
        }
        let Some(rt) = self.runtime.as_ref() else {
            // A12 — no runtime means no transport at all (a capture seed):
            // the wire-bound action is refused visibly, never dropped.
            self.refuse_no_conversation(cx, action);
            return;
        };
        // #29d — `connection.retry` replays the production handshake. It must
        // run BEFORE the conv guard: a retry is exactly for the case where the
        // initial connect failed and `bridge.conv` is still None.
        if let actions::Effect::Screen(crate::screens::palette::Effect::Retry) = effect {
            let bridge = self.bridge.clone();
            // Retry the server the person is actually on (Connect / pairing),
            // falling back to the env default before any connection.
            let base = screens::recents::endpoint();
            let bearer = std::env::var("OCTOS_BEARER").unwrap_or_default();
            // A19 — the plan's profile (override, else remembered, else none).
            let profile = screens::launch::planned_profile(&base);
            let cwd = std::env::var("OCTOS_WORKSPACE_CWD").ok();
            let connected = {
                let _guard = rt.enter();
                crate::flow::Conversation::connect(
                    &base,
                    &bearer,
                    &profile,
                    cwd.clone(),
                    Some(Arc::new(|| SignalToUI::set_ui_signal())),
                )
            };
            match connected {
                Ok((conv, mut evt_rx)) => {
                    let conv = Arc::new(conv);
        // A7: the turn controller starts queued prompts on the runtime.
        conv.attach();
                    {
                        let mut b = bridge.lock().unwrap();
                        b.store = conv.store.clone();
                        b.ui = conv.ui();
                        b.conv = Some(conv.clone());
                    }
                    ::log::info!("octoscode: connection.retry connected");
                    rt.spawn(async move {
                        while let Some(evt) = evt_rx.recv().await {
                            // A10 — the peer manager's staged/closed.
                            screens::peers::note_transport_event(&conv, &evt);
                            let e = conv.on_event(evt);
                            ::log::debug!("[octoscode] {e:?}");
                            SignalToUI::set_ui_signal();
                        }
                    });
                }
                Err(e) => ::log::warn!("octoscode: connection.retry: {e}"),
            }
            return;
        }
        let Some(conv) = conv else {
            // A12 — was a log line only (the judge tour: /review, /undo …
            // typed with no connection did nothing visible). The banner now
            // says what was not done; the composer keeps its text.
            self.refuse_no_conversation(cx, action);
            return;
        };
        // A12 — every arm below needs the wire: during an outage it is
        // refused on the banner instead of failing deep in a surface.
        if conv.in_outage() {
            self.refuse_outage_generic(cx, action);
            return;
        }
        // Entry #29c: the stage-C screens own their action ids (the cards'
        // service-actions events); route them through the production client.
        if screens::research::owns(action) {
            let action = action.to_string();
            let store = store.clone();
            rt.spawn(async move {
                if let Err(e) =
                    screens::research::perform(&conv, &action, &store, None).await
                {
                    ::log::warn!("octoscode: screens: {action:?}: {e}");
                }
            });
            return;
        }
        // D3b — board-3 screens 5-8: the cards' NAV events write their store
        // seams (thinking prefs, folded-thinking rows, the resume gate).
        if screens::board3::owns(action) {
            let action = action.to_string();
            let store = store.clone();
            rt.spawn(async move {
                if let Err(e) = screens::board3::perform(&action, &store) {
                    ::log::warn!("octoscode: screens: {action:?}: {e}");
                }
            });
            return;
        }
        // P4f1: the history mutations (undo/rewind/fork) behind the history
        // dialog's three titles. The dialog itself is a design-flow surface;
        // these are the production paths it dispatches into.
        if screens::history::owns(action) {
            let action = action.to_string();
            let store = store.clone();
            rt.spawn(async move {
                if let Err(e) =
                    screens::history::perform(&conv, &action, &store, None).await
                {
                    ::log::warn!("octoscode: screens: {action:?}: {e}");
                }
            });
            return;
        }
        // P4d4: the media (attachment draft) and peers (roster axis) surfaces.
        // The dialogs themselves are design-flow surfaces; these own the state
        // and production paths they dispatch into.
        if screens::media::owns(action) || screens::peers::owns(action) {
            let action = action.to_owned();
            let store = store.clone();
            rt.spawn(async move {
                if let Err(e) = screens::perform_control(&conv, &action, &store).await {
                    ::log::warn!("octoscode: screens: {action:?}: {e}");
                }
            });
            return;
        }
        if screens::transcript::owns(action) {
            let store = store.clone();
            rt.spawn(async move {
                if let Err(e) = screens::transcript::perform(&conv, &store).await {
                    ::log::warn!("octoscode: screens: composer.copy_transcript: {e}");
                    screens::toasts::failed(screens::toasts::Op::CopyConversation, &e.to_string());
                }
            });
            return;
        }
        if screens::models::owns(action) {
            let action = action.to_string();
            let store = store.clone();
            rt.spawn(async move {
                // A5: the outcome reaches the app log (the click walk's
                // receipt) and the UI wakes after the fold.
                match screens::models::perform(&conv, &action, &store).await {
                    Ok(_) => makepad_widgets::log!("[octoscode] screens: {action} done"),
                    Err(e) => makepad_widgets::log!("[octoscode] screens: {action}: {e}"),
                }
                SignalToUI::set_ui_signal();
            });
            return;
        }
        match effect {
            actions::Effect::Refresh => {
                rt.spawn(async move {
                    if let Err(e) = conv.refresh_sessions().await {
                        ::log::warn!("octoscode: session.refresh: {e}");
                        screens::toasts::failed(screens::toasts::Op::Refresh, &e.to_string());
                    }
                });
            }
            // Card #14 defect 4: "New chat" mints a FRESH session id, so a new
            // chat never reuses the previous run's context.
            actions::Effect::NewChat => {
                // #19 — the active chat is still empty: it stays, focused,
                // instead of another empty chat piling up in the sidebar.
                if let Some(id) = conv.empty_chat_to_keep(flow::NewChatScope::Any) {
                    makepad_widgets::log!("[octoscode] new chat: kept the empty chat {id}");
                    self.focus_composer(cx);
                    return;
                }
                let cwd = std::env::var("OCTOS_WORKSPACE_CWD").ok();
                rt.spawn(async move {
                    match conv.new_chat(cwd).await {
                        Ok(id) => ::log::info!("octoscode: new chat opened {id}"),
                        Err(e) => {
                            makepad_widgets::log!("[octoscode] new chat dropped: {e}");
                            // A Mac: the alert with Try Again; a phone: the toast.
                            screens::start_alert::failed(&e.to_string(), screens::start_alert::Retry::NewChat);
                        }
                    }
                });
            }
            actions::Effect::Submit => {
                rt.spawn(async move {
                    if let Err(e) = conv.submit_composer().await {
                        makepad_widgets::log!("[octoscode] submit dropped: {e}");
                        screens::toasts::failed(screens::toasts::Op::Send, &e.to_string());
                    }
                });
            }
            // A22 — the turn-scoped effects have ONE performer
            // (`actions::perform_turn`): the Stop button, Escape and `/stop`
            // all resolve `turn.interrupt` and reach the wire through it.
            effect @ (actions::Effect::Steer { .. } | actions::Effect::Interrupt { .. }) => {
                let name = action.to_owned();
                // A26 — a refused steer / stop reaches the error toast.
                let op = match effect {
                    actions::Effect::Steer { .. } => screens::toasts::Op::Steer,
                    _ => screens::toasts::Op::Stop,
                };
                rt.spawn(async move {
                    if let Some(Err(e)) = actions::perform_turn(effect, &conv).await {
                        ::log::warn!("octoscode: {name}: {e}");
                        screens::toasts::failed(op, &e.to_string());
                    }
                });
            }
            actions::Effect::Open(session) => {
                // The row CLICK's decision is the Conversation's
                // (`flow::RowClick`): #34a row 190 — re-selecting the CURRENT
                // thread never re-opens it.
                match conv.row_click(&session) {
                    crate::flow::RowClick::AlreadyOpen => {
                        ::log::info!("octoscode: thread.open {session} — already active, no re-open");
                        return;
                    }
                    crate::flow::RowClick::Reopen => {
                        ::log::info!("octoscode: thread.open {session} — its history could not be read: opening it again");
                    }
                    crate::flow::RowClick::Open => {}
                }
                // A19b — a listed Session opens WITH its workspace, as the web
                // opens a catalog row (`App.tsx:1778-1783`): a folder-less open
                // reads another store, and its history would not show.
                let cwd = std::env::var("OCTOS_WORKSPACE_CWD").ok().or_else(|| conv.resume_cwd(&session));
                // A9 — a session switch is in flight until the open settles
                // (the web's `transitioning`: Activity warns and refuses).
                screens::activity::note_switch_started();
                rt.spawn(async move {
                    match conv.open_session(&session, cwd).await {
                        Ok(id) => ::log::info!("octoscode: thread.open opened {id}"),
                        Err(e) => {
                            ::log::warn!("octoscode: thread.open: {e}");
                            screens::toasts::failed(screens::toasts::Op::OpenSession, &e.to_string());
                        }
                    }
                    screens::activity::note_switch_finished();
                    SignalToUI::set_ui_signal();
                });
            }
            // #29d — palette commands route to the EXISTING production effects
            // (fail closed: only commands with a native effect and an advertised
            // feature reach here, or they resolved to Unhandled).
            actions::Effect::Screen(crate::screens::palette::Effect::Run(effect_id, name)) => {
                match effect_id {
                    Some("session.refresh") => {
                        rt.spawn(async move {
                            if let Err(e) = conv.refresh_sessions().await {
                                ::log::warn!("octoscode: palette.run {name}: session.refresh: {e}");
                                screens::toasts::failed(screens::toasts::Op::Refresh, &e.to_string());
                            }
                        });
                    }
                    // Fail closed with the command's own name: the table only
                    // ships effects the native client can actually perform, so
                    // this names a wiring gap, never a silent no-op.
                    other => ::log::warn!(
                        "octoscode: palette.run {name}: no native effect ({other:?})"
                    ),
                }
            }
            // Handled above / needs `cx` (copy).
            actions::Effect::ToggleTool(_)
            | actions::Effect::Unhandled(_)
            | actions::Effect::UiChrome(_)
            | actions::Effect::CopyAnswer => {}
            actions::Effect::Screen(other) => match other {
                crate::screens::palette::Effect::Run(..) => unreachable!("matched above"),
                crate::screens::palette::Effect::Move(_)
                | crate::screens::palette::Effect::QuerySet
                | crate::screens::palette::Effect::Unhandled(_) => {}
                // #35d: CopyReport returns from the UI-local arm above (it is
                // the one that writes), so this arm is only a no-op guard.
                crate::screens::palette::Effect::CopyReport(_) => {}
                crate::screens::palette::Effect::Retry => {}
            },
        }
    }

    /// A5 — run one dialog-host action (`screens::dialog::resolve`): open a
    /// dialog (closing the palette, the web's run-dismisses-the-listbox) and
    /// perform its on-open loads, close it, or run one of the loads.
    fn perform_dialog(&mut self, cx: &mut Cx, action: &str) {
        let effect = screens::dialog::resolve(action);
        makepad_widgets::log!("[octoscode] dialog action: {action}");
        match &effect {
            screens::dialog::Effect::Open(_) | screens::dialog::Effect::Close => {
                // A10 — closing an autonomy dialog suspends its families (the
                // web store's effect lease): an in-flight read answers into a
                // superseded revision and never publishes.
                if effect == screens::dialog::Effect::Close {
                    let store = { self.bridge.lock().unwrap().store.clone() };
                    screens::autonomy::suspend(&store);
                }
                let opened = screens::dialog::apply(&effect);
                if let Some(d) = opened {
                    let ui = { self.bridge.lock().unwrap().ui.clone() };
                    if let Ok(mut u) = ui.lock() {
                        u.set_palette_open(false);
                    }
                    // The modal takes the focus from the composer, so a
                    // phone's on-screen keyboard closes instead of covering
                    // the sheet (the web's ModalSurface moves focus inside).
                    cx.set_key_focus(Area::Empty);
                    for id in d.on_open() {
                        self.perform_action(cx, id, 0);
                    }
                }
                self.sync_labels(cx);
                self.view.redraw(cx);
                return;
            }
            screens::dialog::Effect::Unhandled(id) => {
                ::log::warn!("octoscode: unhandled dialog action {id:?}");
                return;
            }
            // A5 — the web's explicit confirm steps: ask shows the confirm
            // card, Confirm performs the asked action through its owner,
            // Cancel returns to the dialog.
            screens::dialog::Effect::Ask(asked) => {
                // A10 — "Review installation": the source fields' text is
                // what the confirmation names (and later installs).
                if asked == "skills.install_source" {
                    let repo = self
                        .view
                        .text_input(cx, &[LiveId::from_str(screens::dialog::SKILLS_SOURCE_REPO_INPUT)])
                        .text();
                    let branch = self
                        .view
                        .text_input(cx, &[LiveId::from_str(screens::dialog::SKILLS_SOURCE_BRANCH_INPUT)])
                        .text();
                    screens::dialog::set_skills_source(&repo, &branch);
                    if repo.trim().is_empty() {
                        screens::dialog::set_notice(i18n::tr("Type the repository or server-side path first."));
                    }
                }
                let store = { self.bridge.lock().unwrap().store.clone() };
                let c = screens::dialog::confirmation_for(asked, &store);
                makepad_widgets::log!("[octoscode] dialog confirm asked: {asked} ({})", c.is_some());
                screens::dialog::set_confirm(c);
                self.sync_labels(cx);
                self.view.redraw(cx);
                return;
            }
            screens::dialog::Effect::Confirm => {
                let pending = screens::dialog::pending_confirm();
                screens::dialog::set_confirm(None);
                if let Some(c) = pending {
                    makepad_widgets::log!("[octoscode] dialog confirmed: {}", c.action);
                    self.perform_action(cx, &c.action, 0);
                }
                self.sync_labels(cx);
                self.view.redraw(cx);
                return;
            }
            screens::dialog::Effect::Cancel => {
                screens::dialog::set_confirm(None);
                makepad_widgets::log!("[octoscode] dialog confirm cancelled");
                self.sync_labels(cx);
                self.view.redraw(cx);
                return;
            }
            // A5 — the autonomy create forms (Set goal, New loop): open seeded
            // from a non-command composer draft, submit, cancel.
            screens::dialog::Effect::OpenForm(form_action) => {
                let draft = {
                    let ui = self.bridge.lock().unwrap().ui.clone();
                    let d = ui.lock().unwrap().draft();
                    d
                };
                let seed = if draft.trim_start().starts_with('/') { String::new() } else { draft };
                let f = screens::dialog::form_for(form_action, &seed);
                makepad_widgets::log!("[octoscode] dialog form opened: {form_action} ({})", f.is_some());
                screens::dialog::set_form(f);
                self.sync_labels(cx);
                self.view.redraw(cx);
                return;
            }
            screens::dialog::Effect::SubmitForm => {
                self.submit_dialog_form(cx);
                return;
            }
            screens::dialog::Effect::CancelForm => {
                screens::dialog::set_form(None);
                makepad_widgets::log!("[octoscode] dialog form cancelled");
                self.sync_labels(cx);
                self.view.redraw(cx);
                return;
            }
            // A10 — the loop form's cadence: keep what was typed, rebuild the
            // fields for the chosen mode.
            // n11o (E9 5): a Mac's interval stepper, its unit pop-up and the
            // pop-up's menu. What was typed stays (a remount takes the fields'
            // text from the form).
            screens::dialog::Effect::FormStep(by) => {
                if let Some(mut form) = screens::dialog::pending_form() {
                    let values = self.dialog_form_values(cx, &form);
                    for (field, v) in form.fields.iter_mut().zip(&values) {
                        field.2 = v.clone();
                    }
                    if let (Some(unit), Some(field)) = (form.unit, form.fields.get_mut(1)) {
                        field.2 = screens::dialog::stepped_interval(&field.2, unit, *by);
                    }
                    screens::dialog::set_form(Some(form));
                }
                self.sync_labels(cx);
                self.view.redraw(cx);
                return;
            }
            screens::dialog::Effect::FormUnitMenu => {
                let opening = screens::dialog::unit_menu().is_none();
                if let Some(mut form) = screens::dialog::pending_form() {
                    let values = self.dialog_form_values(cx, &form);
                    for (field, v) in form.fields.iter_mut().zip(&values) {
                        field.2 = v.clone();
                    }
                    let popup = LiveId::from_str(&screens::dialog::form_input_id(form.dialog, "lf_unit"));
                    let unit = form.unit;
                    screens::dialog::set_form(Some(form));
                    if opening {
                        let origin = self.view.area().rect(cx).pos;
                        let r = self.view.widget(cx, &[live_id!(dialog_splash), popup]).area().rect(cx);
                        screens::dialog::set_unit_menu((r.size.x > 0.0).then(|| screens::board3::seats::Anchor {
                            x: r.pos.x - origin.x,
                            y: r.pos.y - origin.y,
                            w: r.size.x,
                            h: r.size.y,
                        }));
                        if screens::dialog::unit_menu().is_some() {
                            screens::dialog::set_unit_cursor(unit);
                        }
                    }
                    makepad_widgets::log!("[octoscode] dialog form unit menu: {}", if opening { "open" } else { "closed" });
                }
                self.sync_labels(cx);
                self.view.redraw(cx);
                return;
            }
            screens::dialog::Effect::FormUnitCursor(by) => {
                if let (Some(mut form), Some(at), Some(cursor)) =
                    (screens::dialog::pending_form(), screens::dialog::unit_menu(), screens::dialog::unit_cursor())
                {
                    let values = self.dialog_form_values(cx, &form);
                    for (field, v) in form.fields.iter_mut().zip(&values) {
                        field.2 = v.clone();
                    }
                    screens::dialog::set_form(Some(form));
                    screens::dialog::set_unit_menu(Some(at));
                    screens::dialog::set_unit_cursor(Some(screens::dialog::stepped_unit(cursor, *by)));
                }
                self.sync_labels(cx);
                self.view.redraw(cx);
                return;
            }
            screens::dialog::Effect::FormUnit(unit) => {
                if let Some(mut form) = screens::dialog::pending_form() {
                    let values = self.dialog_form_values(cx, &form);
                    for (field, v) in form.fields.iter_mut().zip(&values) {
                        field.2 = v.clone();
                    }
                    if form.unit.is_some() {
                        form.unit = Some(*unit);
                    }
                    makepad_widgets::log!("[octoscode] dialog form unit: {unit}");
                    screens::dialog::set_form(Some(form));
                }
                self.sync_labels(cx);
                self.view.redraw(cx);
                return;
            }
            screens::dialog::Effect::FormMode(mode) => {
                if let Some(form) = screens::dialog::pending_form() {
                    let values = self.dialog_form_values(cx, &form);
                    let prompt = values.first().cloned().unwrap_or_default();
                    // n11o (E9 5): a Mac's number and unit, composed, so the rebuild keeps both.
                    let interval = screens::dialog::form_interval(&form, &values);
                    screens::dialog::set_form(Some(screens::dialog::loop_form(mode, &prompt, &interval)));
                    makepad_widgets::log!("[octoscode] dialog form mode: {mode}");
                }
                self.sync_labels(cx);
                self.view.redraw(cx);
                return;
            }
            _ => {}
        }
        let conv = { self.bridge.lock().unwrap().conv.clone() };
        let (Some(rt), Some(conv)) = (self.runtime.as_ref(), conv) else {
            makepad_widgets::log!("[octoscode] dialog load {action}: no connection");
            return;
        };
        let action = action.to_owned();
        rt.spawn(async move {
            let out = match effect {
                screens::dialog::Effect::RefreshProfile => {
                    screens::models::refresh(&conv, &conv.store).await.map(|n| format!("{n} reads"))
                }
                screens::dialog::Effect::RefreshContext => {
                    screens::models::refresh_context(&conv, &conv.store)
                        .await
                        .map(|applied| format!("applied={applied}"))
                }
                screens::dialog::Effect::RefreshFleet => {
                    screens::fleet::refresh(&conv, &conv.store).await.map(|n| format!("{n} reads"))
                }
                // A31 — the Skills dialog's Background jobs (parity row 15).
                screens::dialog::Effect::RefreshSkillJobs => screens::skill_jobs::refresh(&conv, &conv.store).await,
                _ => Ok(String::new()),
            };
            match out {
                Ok(what) => makepad_widgets::log!("[octoscode] dialog load {action}: {what}"),
                Err(e) => makepad_widgets::log!("[octoscode] dialog load {action}: {e}"),
            }
            SignalToUI::set_ui_signal();
        });
    }

    /// A5 — run palette row `index` (a [`screens::palette::COMMANDS`] index):
    /// the row's effect through the existing owners. The palette closes and a
    /// slash draft that typed the command is consumed (`/btw <question>` keeps
    /// its question for the aside).
    fn run_palette_row(&mut self, cx: &mut Cx, index: usize, args: &str) {
        // A12 — during an outage a command is refused on the banner BEFORE
        // the typed `/command` is cleared below (every row needs the wire).
        if let Some(cmd) = screens::palette::COMMANDS.get(index) {
            if self.refuse_palette_offline(cx, cmd.name) {
                return;
            }
        }
        let (store, ui) = {
            let b = self.bridge.lock().unwrap();
            (b.store.clone(), b.ui.clone())
        };
        let effect = {
            let ctx = bindings::Ctx::new(&store, &ui);
            screens::palette::resolve("palette.run", index, &ctx)
        };
        {
            let mut u = ui.lock().unwrap();
            u.set_palette_open(false);
            if u.draft().trim_start().starts_with('/') {
                u.set_draft_inner(String::new());
            }
        }
        screens::palette::set_query("");
        // The web's command layer (`intent.ts`): only `/btw` (its question)
        // and `/review` (its instructions) take arguments; any other command
        // with arguments is REPORTED, never run and never sent.
        if !args.trim().is_empty() {
            if let screens::palette::Effect::Run(Some(id), name) = &effect {
                if !matches!(*id, "aside.ask" | "dialog.open.review") && !id.starts_with("compose:") {
                    let session = store.active_session().unwrap_or_default();
                    store.domains.session.timeline.append(
                        &session,
                        Some(screens::palette::next_receipt_turn()),
                        screens::palette::REPORT_KIND,
                        i18n::tr1(
                            "Arguments for {value0} are not supported in this native build. \
                             Open the command without arguments to use its controls. \
                             Nothing was sent to the model.",
                            name,
                        ),
                    );
                    makepad_widgets::log!("[octoscode] palette run {name}: arguments reported");
                    self.sync_labels(cx);
                    self.view.redraw(cx);
                    return;
                }
            }
        }
        match effect {
            screens::palette::Effect::Run(Some(id), name) => {
                makepad_widgets::log!("[octoscode] palette run {name} -> {id}");
                match id {
                    "aside.ask" => {
                        // A29 — the web's chooseCommand SUBMITS `/btw`
                        // (`App.tsx:1591-1594`): without a question that is
                        // the usage hint (`intent.ts:96-104`); with one, the
                        // aside of the ACTIVE Session, captured now
                        // (`Conversation::btw_command`, flow_btw.rs).
                        let conv = { self.bridge.lock().unwrap().conv.clone() };
                        if let (Some(rt), Some(conv)) = (self.runtime.as_ref(), conv) {
                            let question = args.trim().to_owned();
                            rt.spawn(async move {
                                let admitted = conv.btw_command(&question).await;
                                makepad_widgets::log!("[octoscode] palette /btw: {admitted:?}");
                                SignalToUI::set_ui_signal();
                            });
                        }
                    }
                    // A5 — a board-3 command row: submit `/name args` through
                    // the command layer (exactly the typed path).
                    c if c.starts_with("compose:") => {
                        let cmd = c.trim_start_matches("compose:");
                        let text = if args.trim().is_empty() {
                            cmd.to_owned()
                        } else {
                            format!("{cmd} {}", args.trim())
                        };
                        ui.lock().unwrap().set_draft_inner(text);
                        self.perform_action(cx, bindings::ACTION_SUBMIT, 0);
                    }
                    // A Mac shows what it is about to change: the pill's menu, not a blind cycle.
                    "permission.cycle" if crate::desk::active() => {
                        let out = screens::board3::host::open(screens::board3::host::Dialog::Permission);
                        self.board3_outcome(cx, out);
                    }
                    "permission.cycle" => {
                        let conv = { self.bridge.lock().unwrap().conv.clone() };
                        if let (Some(rt), Some(conv)) = (self.runtime.as_ref(), conv) {
                            screens::workspace::spawn(
                                screens::workspace::Effect::CyclePermissionMode,
                                rt,
                                conv,
                            );
                        }
                    }
                    other => self.perform_action(cx, other, 0),
                }
            }
            screens::palette::Effect::Unhandled(why) => {
                makepad_widgets::log!("[octoscode] palette run refused: {why}");
            }
            _ => {}
        }
        self.sync_labels(cx);
        self.view.redraw(cx);
    }

    /// A5 — the open create form's Create: read its inputs, compose the
    /// entry text, run the autonomy action through its table; a refusal
    /// stays on the form with its reason (the typed values kept).
    fn submit_dialog_form(&mut self, cx: &mut Cx) {
        let Some(mut form) = screens::dialog::pending_form() else {
            return;
        };
        let values = self.dialog_form_values(cx, &form);
        for (field, v) in form.fields.iter_mut().zip(&values) {
            field.2 = v.clone();
        }
        let value = screens::dialog::form_value(&values);
        let (store, ui, conv) = {
            let b = self.bridge.lock().unwrap();
            (b.store.clone(), b.ui.clone(), b.conv.clone())
        };
        let effect = {
            let ctx = bindings::Ctx::new(&store, &ui);
            // A10: the loop (cadence) and monitor forms build their effect
            // from the fields directly; the gate still runs first.
            match screens::dialog::form_effect(&form, &values) {
                Some(_) if !screens::autonomy::action_advertised(&form.action, &store) => {
                    screens::autonomy::Effect::Unhandled(format!("{}[not-advertised]", form.action))
                }
                Some(e) => e,
                None => screens::autonomy::resolve(&form.action, 0, Some(&value), &ctx),
            }
        };
        if let screens::autonomy::Effect::Unhandled(why) = &effect {
            makepad_widgets::log!("[octoscode] dialog form refused: {why}");
            form.error = Some(
                screens::dialog::notice_for_refusal(why)
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("{} did not run ({why}).", form.submit_label)),
            );
            screens::dialog::set_form(Some(form));
        } else if crate::desk::active() && self.runtime.is_some() && conv.is_some() {
            // A Mac's form waits for the server: a refusal comes back to it,
            // under its fields, with what was typed (`dialog::settle_form`).
            if !screens::dialog::begin_submit(&form.action) {
                makepad_widgets::log!("[octoscode] dialog form: {} already sent, waiting for the answer", form.action);
                return;
            }
            makepad_widgets::log!("[octoscode] dialog form submitted: {} {value:?}", form.action);
            let (action, dialog) = (form.action.clone(), form.dialog);
            form.error = None;
            screens::dialog::set_form(Some(form));
            if let (Some(rt), Some(conv)) = (self.runtime.as_ref(), conv) {
                rt.spawn(async move {
                    let what = format!("{effect:?}");
                    let out = screens::autonomy::apply(effect, &conv).await;
                    match &out {
                        Ok(()) => makepad_widgets::log!("[octoscode] autonomy action done: {what}"),
                        Err(e) => makepad_widgets::log!("[octoscode] autonomy action {what}: {e}"),
                    }
                    let kept = screens::dialog::settle_form(&action, out.as_ref().err().map(String::as_str));
                    if kept && out.is_err() {
                        // The form says it; the list does not say it again.
                        if let Some(family) = screens::dialog::family_of(dialog) {
                            conv.store.domains.autonomy.clear_error(family);
                        }
                        makepad_widgets::log!("[octoscode] dialog form refused by the server: the form keeps it");
                    }
                    SignalToUI::set_ui_signal();
                });
            }
        } else {
            makepad_widgets::log!("[octoscode] dialog form submitted: {} {value:?}", form.action);
            screens::dialog::set_form(None);
            if let (Some(rt), Some(conv)) = (self.runtime.as_ref(), conv) {
                screens::autonomy::spawn(effect, rt, conv);
            }
        }
        self.sync_labels(cx);
        self.view.redraw(cx);
    }

    /// A10 — the open form's fields' current text (read from the mounted
    /// inputs), in field order.
    fn dialog_form_values(&mut self, cx: &mut Cx, form: &screens::dialog::Form) -> Vec<String> {
        form.fields
            .iter()
            .map(|(id, _, _)| {
                let wid = LiveId::from_str(&screens::dialog::form_input_id(form.dialog, id));
                self.view.text_input(cx, &[wid]).text()
            })
            .collect()
    }

    /// A5 — search the skill registry for `q` (the Skills dialog's box):
    /// `profile/skills/registry/search` folds the packages, the card re-lowers;
    /// a failure is the dialog's alert line.
    fn search_skills(&mut self, cx: &mut Cx, q: String) {
        let q = q.trim().to_owned();
        screens::dialog::set_skills_query(Some(q.clone()));
        let conv = { self.bridge.lock().unwrap().conv.clone() };
        let (Some(rt), Some(conv)) = (self.runtime.as_ref(), conv) else {
            makepad_widgets::log!("[octoscode] skills search {q:?}: no connection");
            return;
        };
        makepad_widgets::log!("[octoscode] skills search: {q:?}");
        rt.spawn(async move {
            match screens::models::search_registry(&conv, &conv.store, &q).await {
                Ok(n) => makepad_widgets::log!("[octoscode] skills search {q:?}: {n} package(s)"),
                Err(e) => {
                    makepad_widgets::log!("[octoscode] skills search {q:?}: {e}");
                    screens::dialog::set_notice(e);
                }
            }
            SignalToUI::set_ui_signal();
        });
        self.sync_labels(cx);
    }

    /// A5 — the palette list shows its rows without an empty tail: 34 px per
    /// suggestion, 1..6 rows (the web's palette fits its content up to
    /// min(360, 45dvh)); re-applied only when the count changes.
    fn fit_palette_list(&mut self, cx: &mut Cx) {
        let n = {
            let b = self.bridge.lock().unwrap();
            screens::palette::suggestions(&b.store, &screens::palette::query_text()).len()
        };
        let desk = crate::desk::active();
        // A Mac's rows are 28 points, and no match says so instead of a blank row.
        let h = if !desk {
            34.0 * n.clamp(1, 6) as f64
        } else if n == 0 {
            1.0
        } else {
            28.0 * n.min(7) as f64
        };
        if desk {
            self.view.widget(cx, ids!(palette_none)).set_visible(cx, n == 0);
            self.view
                .label(cx, ids!(palette_none_label))
                .set_text(cx, &crate::desk::title(crate::i18n::tr("No matching commands")));
        }
        if (h - self.palette_list_h).abs() > 0.5 {
            self.palette_list_h = h;
            let mut list = self.view.widget(cx, ids!(palette_list));
            script_apply_eval!(cx, list, { height: #(h) });
        }
    }

    /// A5 — mount the open dialog (or hide the dock): lowered for the
    /// OctosCode area's current size, its taps published for the Actions loop.
    fn sync_dialog(&mut self, cx: &mut Cx) {
        let open = screens::dialog::current();
        self.view.widget(cx, ids!(dialog_dock)).set_visible(cx, open.is_some());
        let Some(d) = open else {
            self.dialog_taps.clear();
            return;
        };
        let size = self.view.area().rect(cx).size;
        let (mut w, mut h) = if size.x > 0.0 && size.y > 0.0 {
            (size.x, size.y)
        } else {
            (self.window_w.max(990.0), 600.0)
        };
        // The same authority sync_chrome takes (#28e3, A3's `env_frame`):
        // OCTOSENSE_WINDOW_SIZE IS the module's frame when present, so the
        // phone check (360x780) lowers the phone sheet.
        if let Some((ew, eh)) = env_frame() {
            w = w.min(ew);
            h = h.min(eh);
        }
        let (store, ui) = {
            let b = self.bridge.lock().unwrap();
            (b.store.clone(), b.ui.clone())
        };
        let lowered = {
            let ctx = bindings::Ctx::new(&store, &ui);
            screens::dialog::lower(d, &ctx, w, h)
        };
        match lowered {
            Ok(m) => {
                if !m.missing.is_empty() {
                    let key = format!("{:?}", m.missing);
                    if self.dialog_err.as_deref() != Some(key.as_str()) {
                        makepad_widgets::log!(
                            "[octoscode] dialog {}: {} control(s) drawn but not wired: {key}",
                            d.id(),
                            m.missing.len()
                        );
                        self.dialog_err = Some(key);
                    }
                }
                self.dialog_taps = m
                    .taps
                    .iter()
                    .map(|(n, e)| (LiveId::from_str(n), e.clone()))
                    .collect();
                self.dialog_events.extend(m.taps.iter().map(|(_, e)| e.clone()));
                let splash = self.view.splash(cx, ids!(dialog_splash));
                match self.mounts.mount(cx, &splash, &screens::taps::native_clicks_only(&m.dsl)) {
                    Ok(true) => makepad_widgets::log!(
                        "[octoscode] dialog {} mounted: frame {:.0}x{:.0} scale {:.3}, {} tap(s)",
                        d.id(),
                        m.frame.0,
                        m.frame.1,
                        m.scale,
                        m.taps.len()
                    ),
                    Ok(false) => {}
                    Err(e) => makepad_widgets::log!("[octoscode] dialog {} mount: {e}", d.id()),
                }
            }
            Err(e) => {
                if self.dialog_err.as_deref() != Some(e.as_str()) {
                    makepad_widgets::log!("[octoscode] dialog {} lower: {e}", d.id());
                    self.dialog_err = Some(e);
                }
            }
        }
    }

    /// #A2: run one board-1 event (a click, an input's live text, a Return, a
    /// QR answer) through its owner, then perform the work it asks for.
    fn perform_board1(&mut self, cx: &mut Cx, action: &str, value: Option<&str>) {
        if value.is_none() {
            makepad_widgets::log!("[octoscode] board1 action: {action}");
        }
        if action == "host.providers" {
            self.perform_action(cx, action, 0);
            return;
        }
        for work in screens::board1::route(action, value) {
            self.perform_board1_work(cx, work);
        }
    }

    /// #A2: one board-1 [`screens::board1::Work`]. The UI-integration halves
    /// (hand a token to the connect path, prefill the form, the platform
    /// scanner, Forget) happen here; the protocol halves run on the runtime.
    fn perform_board1_work(&mut self, cx: &mut Cx, work: screens::board1::Work) {
        use screens::board1::Work;
        match work {
            Work::PickFolder => {
                cx.open_select_folder_dialog(FileDialog::new().set_title(i18n::tr("Choose Workspace Folder").to_owned()));
            }
            Work::Connect { server, token } => {
                // The production connect path (the Connect screen's own):
                // fill the form's draft, then `connect`. The failure fields
                // are cleared first so a failure seen afterwards is THIS
                // attempt's (board1::note_context reads them).
                let screens_ui = self.bridge.lock().unwrap().screens.clone();
                if let Ok(mut ui) = screens_ui.lock() {
                    ui.server = server;
                    ui.token = token;
                    ui.failure = None;
                    ui.raw_error = None;
                    ui.endpoint_error = None;
                }
                self.connect_key = None;
                self.perform_screen_action("connect", None);
            }
            Work::LeaveToForm { server } => {
                if let Some(server) = server {
                    let screens_ui = self.bridge.lock().unwrap().screens.clone();
                    let mut ui = screens_ui.lock().unwrap_or_else(|e| e.into_inner());
                    ui.endpoint_error = screens::connect::endpoint_error(&server);
                    ui.server = server;
                }
                self.connect_key = None;
            }
            Work::Scan => cx.show_qr_scanner(),
            // A23 — the provider editor opened from the providers dialog
            // closed: the dialog returns (re-read) with the editor's line.
            Work::ReturnToProviders { notice } => {
                let outcome = screens::board3::host::reopen_routes(notice);
                self.board3_outcome(cx, outcome);
            }
            // A23 — the GLM-5.3-Flash guidance's "Official guide".
            Work::OpenUrl(url) => cx.open_url(&url, OpenUrlInPlace::No),
            Work::Forget => {
                // Walk 112: the credential goes and the connect form returns
                // empty — the same Offline the drawer's Disconnect sets.
                let (store, screens_ui) = {
                    let b = self.bridge.lock().unwrap();
                    (b.store.clone(), b.screens.clone())
                };
                if let Ok(mut ui) = screens_ui.lock() {
                    ui.token.clear();
                    // A11: the attempt that went live is over — the card
                    // that returns reads "Connect", not "Connecting…".
                    ui.connecting = false;
                    // A1: the per-origin token store forgets it too, or the
                    // next start would prefill the forgotten credential.
                    credentials::forget_token(&ui.server);
                }
                // A21 — and nothing restores at the next launch (the web's
                // Forget/Disconnect clear the tab's auto-connect).
                screens::bootstrap::note_disconnect();
                // A11: the card's mounted field still held the forgotten token
                // (an identical card DSL is not remounted): empty it in place,
                // so the form really returns empty (walk 112) and a Connect
                // cannot resend it.
                self.view
                    .text_input(cx, &[live_id!(screen_splash), live_id!(connect_token)])
                    .set_text(cx, "");
                // A11: Forget is pressed inside Settings > Connection; the web
                // returns to "Connect to Octos" with no dialog left. The
                // Settings panel closes too (its dimmer stayed over the
                // first-run chrome).
                let flow_ui = self.bridge.lock().unwrap().ui.clone();
                if let Ok(mut u) = flow_ui.lock() {
                    if u.settings_open() {
                        u.toggle_settings();
                    }
                }
                store.set_connection("Offline".to_owned(), false);
                self.connect_key = None;
                ::log::info!("octoscode: board1 forget — the paired credential is gone");
            }
            other => {
                let conv = self.bridge.lock().unwrap().conv.clone();
                match self.runtime.as_ref() {
                    Some(rt) => screens::board1::spawn(other, rt, conv),
                    None => makepad_widgets::log!("[octoscode] board1 {other:?}: no runtime"),
                }
            }
        }
    }

    /// #A2: mount board 1's dock (and its Settings rows) at the module's
    /// own size; feed it the connection state; run the work an async task
    /// left. Called from `sync_chrome`, so a resize re-lays it out too.
    fn sync_board1(&mut self, cx: &mut Cx) {
        let ctx = {
            let b = self.bridge.lock().unwrap();
            let ui = b.screens.lock().unwrap();
            screens::board1::Context {
                live: b.store.is_live(),
                server: ui.server.clone(),
                connect_failed: ui.failure.is_some() || ui.raw_error.is_some(),
                capabilities: {
                    // Over a shell's port the folder browser lists the
                    // person's folders locally (`browser::list`).
                    let mut caps = b.store.capabilities();
                    if b.conv.as_ref().is_some_and(|c| c.is_hosted()) {
                        caps.push(screens::browser::BROWSE_FEATURE.to_owned());
                    }
                    caps
                },
                methods: b.store.domains.config.supported_methods(),
                hosted: self.embedded_in_octosense,
            }
        };
        screens::board1::note_context(&ctx);
        for work in screens::board1::take_pending() {
            self.perform_board1_work(cx, work);
        }
        let size = self.view.area().rect(cx).size;
        let open = screens::board1::is_open();
        let dock = self.board1_dock_ref(cx);
        dock.set_visible(cx, open);
        if let Some(dsl) = screens::board1::view(size.x, size.y) {
            let splash = dock.splash(cx, ids!(board1_splash));
            // A23 — a state change remounts the surface; keep its body's
            // scroll when it is the SAME surface (board 3's rule): read the
            // offset from the body's first child before the remount.
            let keep_scroll = {
                let sv = dock.widget(cx, &[live_id!(board1_splash), LiveId::from_str(screens::board1::SCROLL_ID)]);
                let top = sv.area().rect(cx).pos.y;
                let mut first = None;
                sv.children(&mut |_, child| {
                    if first.is_none() {
                        first = Some(child.area().rect(cx).pos.y);
                    }
                });
                first.map(|y| (top - y).max(0.0)).unwrap_or(0.0)
            };
            let same_surface = screens::board1::note_mounted();
            let mounted = self.mounts.mount(cx, &splash, &dsl);
            if let Ok(true) = mounted {
                // A35b: one line per REAL remount (the browser walk counts them),
                // and the new controls indexed in one walk of the dock.
                crate::perf::note_board1_mount();
                makepad_widgets::log!("[octoscode] board1 remounted ({} bytes)", dsl.len());
                self.board1_controls = screens::board1::index_controls(&dock);
            }
            match mounted {
                Err(e) => makepad_widgets::log!("[octoscode] board1 mount: {e}"),
                Ok(true) if same_surface && keep_scroll > 0.0 => screens::board1::set_pending_scroll(keep_scroll),
                Ok(_) => {}
            }
        }
        if screens::board1::take_ime_reset() {
            cx.hide_text_ime();
        }
    }

    /// A35b: board 1's dock, a widget-tree search barrier (see its DSL):
    /// the module root finds the dock itself, never what it holds — every
    /// lookup of a board-1 control is rooted here.
    fn board1_dock_ref(&self, cx: &Cx) -> WidgetRef {
        self.view.widget(cx, ids!(board1_dock))
    }

    /// #21: the session strip's row, a widget-tree search barrier (see its
    /// DSL): the module root finds the row itself, never the strip inside.
    fn strip_row_ref(&self, cx: &Cx) -> WidgetRef {
        self.view.widget(cx, ids!(strip_row))
    }

    /// #29a: run one board-2 screen action (`screens::connect::ACTIONS`).
    /// `value` carries an `input.*` payload (the field's live text) when the
    /// caller has one; without it the input effects no-op (the L0 input
    /// wiring lands with #28e's containers).
    fn perform_screen_action(&self, action: &str, value: Option<&str>) {
        // #32h: the terminal proof line (makepad macro — reaches logcat on
        // Android, unlike ::log::info!), fired for EVERY routed screen action.
        makepad_widgets::log!("[octoscode] screen action: {action}");
        let (bridge, store, conv, screens) = {
            let b = self.bridge.lock().unwrap();
            (self.bridge.clone(), b.store.clone(), b.conv.clone(), b.screens.clone())
        };
        let effect = screens::connect::resolve(action, value);
        if value.is_none() && matches!(effect, screens::connect::Effect::Input { .. }) {
            return;
        }
        // UI-local half: the field texts, live validation, the radio.
        let transport = {
            let mut ui = screens.lock().unwrap();
            screens::connect::apply(&mut ui, effect)
        };
        let Some(transport) = transport else { return };
        let Some(rt) = self.runtime.as_ref() else {
            ::log::warn!("octoscode: screen action {action}: no runtime");
            return;
        };
        // The shared connect-and-take-over path: a fresh `Conversation` on the
        // typed address, the event drain re-attached (the same shape as
        // `start`'s), the store's connection row and the screens' failure
        // classification kept current either way.
        let connect_now = move |handle: tokio::runtime::Handle,
                                bridge: Arc<Mutex<Bridge>>,
                                store: Arc<Store>,
                                screens: Arc<Mutex<screens::connect::ConnectUi>>,
                                server: String,
                                token: String,
                                start: screens::launch::Start| {
            let cwd = std::env::var("OCTOS_WORKSPACE_CWD").ok();
            let waker: Arc<dyn Fn() + Send + Sync> = Arc::new(|| SignalToUI::set_ui_signal());
            handle.spawn(async move {
                // A19 — the connection carries the plan's profile id: none on
                // a fresh connection (`connection-bootstrap.ts:21`; the
                // `launch/resolve` answer decides), the remembered one on a
                // restore, OCTOS_PROFILE_ID only as the dev/test override. The
                // #32h discovery (solo login + admin profile ranking) is gone
                // from this path — the web has none; it survives only as the
                // one-time migration (screens::launch::startup).
                // A19b — the migration's profile is resolved before the socket,
                // so the connection carries it (as the previous build's did).
                let start = screens::launch::resolve_migration(&server, start).await;
                let mut profile = start.profile();
                // The socket refuses an empty bearer (401), so "Use local solo
                // server" — and any connect with no token — logs in to a
                // loopback `--solo` server first and carries its session
                // token. Only for this connection: it is not stored
                // (credentials.rs keeps typed tokens); a server without solo
                // login keeps the old empty-token attempt and its failure
                // classification.
                let token = if token.trim().is_empty() {
                    match Conversation::solo_login(&server).await {
                        flow::SoloLogin::Session { token: solo, user } => {
                            makepad_widgets::log!("[octoscode] connect: solo login session");
                            if profile.trim().is_empty() && !user.trim().is_empty() {
                                profile = user;
                            }
                            solo
                        }
                        // Nothing to log in to: dialing with no token would
                        // only be refused as a bad token.
                        flow::SoloLogin::NoProfile => {
                            makepad_widgets::log!(
                                "[octoscode] connect: the solo server has no local profile yet"
                            );
                            if let Ok(mut ui) = screens.lock() {
                                ui.note_connect_error(
                                    screens::connect::NO_SOLO_PROFILE,
                                    &screens::connect::clock_12h(),
                                );
                            }
                            waker();
                            return;
                        }
                        flow::SoloLogin::Unavailable => token,
                    }
                } else {
                    token
                };
                if profile.trim().is_empty() && !token.trim().is_empty() {
                    if let Some(user_id) =
                        Conversation::discover_v2_auth_user_id(&server, &token).await
                    {
                        profile = user_id;
                    }
                }
                match Conversation::connect(&server, &token, &profile, cwd.clone(), Some(waker.clone())) {
                    Ok((conv, evt_rx)) => {
                        screens::recents::set_connected_endpoint(&server);
                        let conv = Arc::new(conv);
        // A7: the turn controller starts queued prompts on the runtime.
        conv.attach();
                        conv.remember_opens(start.remembers());
                        let mut evt_rx = evt_rx;
                        if let Ok(mut b) = bridge.lock() {
                            // #32h: swap ALL THREE, mirroring the start()
                            // path. The closure only set b.conv, so on the
                            // phone the composer's changed events wrote the
                            // draft into the PRE-CONNECT FlowUi while
                            // conv.submit_draft() read the conversation's own
                            // (empty) one: the silent empty-draft return —
                            // no drop log, draft kept, sessions 0 (server
                            // events folded into a store the labels never
                            // read). The conv store carries Live itself, as
                            // on the desktop path.
                            b.store = conv.store.clone();
                            b.ui = conv.ui();
                            b.conv = Some(conv.clone());
                        }
                        if let Ok(mut ui) = screens.lock() {
                            ui.failure = None;
                            ui.raw_error = None;
                            ui.endpoint_error = None;
                            // A1: the bridge now holds THIS attempt's store.
                            ui.attempt_attached = true;
                        }
                        // #32h: THIS is the path the phone's Connect tap takes
                        // (the startup path instrumented in 3f52566/156c321 is
                        // env-gated). c70f1ca's device run exposed the REAL
                        // freeze: open_workspace().await never resolved
                        // because the response needs the event drain, and the
                        // drain only started AFTER this block. The drain goes
                        // FIRST; ensure+open run in their own task with a
                        // 15 s timeout so a wedged request can never hang the
                        // connect path again (the outer loop's prescription).
                        let drv = conv.clone();
                        tokio::spawn(async move {
                            while let Some(evt) = evt_rx.recv().await {
                                // A5 — the same screen folds the start()
                                // drain runs (this is the Connect-tap path).
                                screens::models::note_transport_event(&evt);
                                screens::review::note_transport_event(&evt);
                                screens::autonomy::note_transport_event(&evt);
                                // A10 — the peer manager's staged/closed.
                                screens::peers::note_transport_event(&drv, &evt);
                                let _ = drv.on_event(evt);
                                SignalToUI::set_ui_signal();
                            }
                        });
                        // A19 — the connect-time launch on its own task (the
                        // drain above already runs): a restore, the one-time
                        // migration, or the web's launch with no profile id.
                        // The #32h "session/open failed -> ensure a profile"
                        // fallback is gone: the web never auto-creates.
                        let conv2 = conv.clone();
                        tokio::spawn(async move {
                            makepad_widgets::log!(
                                "[octoscode] live: profile={profile:?} plan={start:?}"
                            );
                            let r = screens::launch::startup(&conv2, start, cwd).await;
                            makepad_widgets::log!("[octoscode] startup: {r:?}");
                            // A20 — a saved link still pending is offered here too.
                            screens::saved_link::offer(&conv2.store);
                            SignalToUI::set_ui_signal();
                        });
                    }
                    Err(e) => {
                        store.set_connection("Offline".to_owned(), false);
                        makepad_widgets::log!("[octoscode] transport open failed: {e}");
                        if let Ok(mut ui) = screens.lock() {
                            ui.note_connect_error(&e, &screens::connect::clock_12h());
                        }
                    }
                }
                waker();
            });
        };
        let handle = rt.handle().clone();
        match transport {
            screens::connect::Effect::Connect { server, token } => {
                // #32h: ::log::info! is NOT routed to logcat on Android (the
                // outer loop's diagnosis — no connect line was ever visible
                // on the 6T); makepad_widgets::log! reaches the platform log.
                makepad_widgets::log!("[octoscode] connect: {server}");
                // A19 — another identity (this origin's stored token differs
                // from the one typed) starts with no remembered Session: the
                // web resets sessionId/profileId/cwd when the endpoint or the
                // token changes (`ConnectionGate.tsx:266-307`). Compared in
                // memory before the store below; never logged.
                screens::remembered::on_connect_identity(&server, &token);
                // A21 — the web's changeConnection + requestConnect: no
                // unattended restore until this connection authenticates.
                screens::bootstrap::adopt_identity(&server, &token);
                // A1: "Stored for this server only" — remember the address
                // (the web's durable endpoint) and this origin's token
                // (credentials.rs: per origin, 0600). The token is never
                // logged; only whether one was stored.
                if let Err(e) = credentials::remember_server(&server) {
                    makepad_widgets::log!("[octoscode] connect: {e}");
                }
                if !token.trim().is_empty() {
                    match credentials::remember_token(&server, &token) {
                        Ok(()) => makepad_widgets::log!(
                            "[octoscode] connect: token stored for {}",
                            credentials::origin(&server).unwrap_or_default()
                        ),
                        Err(e) => makepad_widgets::log!("[octoscode] connect: {e}"),
                    }
                }
                if let Ok(mut ui) = screens.lock() {
                    ui.connecting = true;
                    ui.attempt_attached = false;
                    ui.failure = None;
                    ui.raw_error = None;
                }
                // A19 — the web's plan for this connection (screens::launch::plan).
                let start = screens::launch::plan(&server);
                connect_now(handle, bridge, store, screens, server, token, start);
            }
            // The web's `onConfigured` (`onboarding-submission.ts:126`): once
            // the provider is saved, open the canonical session — here a
            // reconnect under the server-assigned profile id.
            screens::connect::Effect::CreateProfile => {
                let Some(conv) = conv else {
                    if let Ok(mut ui) = screens.lock() {
                        ui.onboarding_error = Some("Connect to a server first.".to_owned());
                    }
                    return;
                };
                let (id, api_key, provider, server) = {
                    let ui = screens.lock().unwrap();
                    (
                        ui.profile_name.trim().to_owned(),
                        ui.api_key.clone(),
                        ui.provider,
                        ui.server.clone(),
                    )
                };
                let client = conv.client().clone();
                // The reconnect keeps this connection's credential (a typed
                // token or the solo login's session), not an empty one.
                let bearer = conv.bearer();
                let screens2 = screens.clone();
                let store2 = store.clone();
                rt.spawn(async move {
                    match screens::connect::run_onboarding(
                        &client, &id, &id, &api_key, provider, None,
                    )
                    .await
                    {
                        Ok(out) => {
                            if let Ok(mut ui) = screens2.lock() {
                                ui.onboarding_error = None;
                                ui.created_profile = Some(out.profile_id.clone());
                            }
                            connect_now(
                                handle, bridge, store2, screens2, server,
                                bearer, screens::launch::Start::Created(out.profile_id),
                            );
                        }
                        Err(e) => {
                            ::log::warn!("octoscode: create_profile: {e}");
                            if let Ok(mut ui) = screens2.lock() {
                                ui.onboarding_error = Some(e);
                            }
                            SignalToUI::set_ui_signal();
                        }
                    }
                });
            }
            // Consumed in `apply`; Unhandled logged there would be noise here.
            screens::connect::Effect::Retry
            | screens::connect::Effect::Input { .. }
            | screens::connect::Effect::SelectProvider(_) => {}
            screens::connect::Effect::Unhandled(id) => {
                ::log::warn!("octoscode: screen action unhandled {id:?}");
            }
        }
    }

    fn sync_labels(&mut self, cx: &mut Cx) {
        // Header labels only. The two virtualized lists are drawn in `draw_walk`
        // (a `PortalList` instantiates its visible items each frame — that is the
        // virtualization: a 2,000-entry timeline builds ~20 rows, not 2,000).
        let (status, sessions) = {
            let b = self.bridge.lock().unwrap();
            (b.store.summary(), b.store.session_count())
        };
        let text = format!("conn: {}", status.trim_start_matches("conn: "));
        self.view.label(cx, ids!(status)).set_text(cx, &text);
        self.view
            .label(cx, ids!(sessions))
            .set_text(cx, &format!("sessions: {sessions}"));
        // #36c r1: the review header's +/- totals are the LIVE sums over the
        // fetched preview. `review.rs:341-348` folds `review.add` / `review.del`
        // from `st.files` — the same sum the web does over the same preview
        // (`DiffReviewDialog.tsx:34-41`). This used to hardcode the board's
        // static "+62 -5", so a review of any other files still showed 62/5.
        // Read the same way as `turn.active` below, and only when the sheet is
        // open: a hidden header must not churn every frame.
        {
            let b = self.bridge.lock().unwrap();
            let open =
                b.ui.lock().map(|u| u.review_open()).unwrap_or(false) || chrome_env().0;
            if open {
                let ctx = bindings::Ctx::new(&b.store, &b.ui);
                let s = |id: &str| {
                    bindings::query(&ctx, id)
                        .and_then(|v| v.as_str().map(str::to_owned))
                        .unwrap_or_default()
                };
                let (add, del) = (s("review.add"), s("review.del"));
                // With no preview folded the bindings resolve to None and the
                // authored placeholder stays (the web's empty state shows no
                // totals either, DiffReviewDialog.tsx:78).
                if !add.is_empty() || !del.is_empty() {
                    self.view
                        .label(cx, ids!(review_totals))
                        .set_text(cx, &format!("{add} {del}"));
                }
            }
        }
        // The #16 `composer` component is the dock's look. It is NOT virtualized
        // (one instance), so it is lowered here rather than in `draw_walk`; its
        // two live slots are the draft and the idle placeholder. Card #21b: it is
        // MOUNTED (evaluated in our VM + `mem::replace` + deep insert), not
        // `set_text` — the latter mints a standalone tree that never seats.
        let bridge = self.bridge.clone();
        let composer_live = {
            let b = self.bridge.lock().unwrap();
            let ctx = bindings::Ctx::new(&b.store, &b.ui);
            bindings::query(&ctx, "turn.active")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
        };
        // #32h TOP: external draft changes reach the EXISTING TextInput via
        // set_text — the lowered DSL no longer carries the draft, so typing
        // never remounts the composer (the mount cache hits: the DSL is
        // stable while focused).
        // A8 — per-Session drafts: a Session switch files the composer's text
        // under the Session it was typed in and restores the new one's own;
        // the durable binding starts once per connection.
        {
            let conv = { self.bridge.lock().unwrap().conv.clone() };
            if let Some(conv) = conv {
                if screens::drafts::needs_bind(conv.scope().authority_epoch) {
                    // A21 — a new connection: the previous identity's drafts
                    // never carry over (the web's resetIdentity) and the tab
                    // drafts follow this connection's identity.
                    screens::drafts::on_new_connection(&conv);
                    // A21 — and its per-connection reads run again: a Connect
                    // after a Disconnect (another identity) is a new store
                    // with no model list and no driver record (the model
                    // seat read "Select a model" after a reconnect).
                    self.chrome.models_requested = false;
                    self.chrome.driver_probe = None;
                    if let Some(rt) = self.runtime.as_ref() {
                        let c = conv.clone();
                        rt.spawn(async move {
                            if let Some(text) = screens::drafts::bind_connection(&c).await {
                                makepad_widgets::log!("[octoscode] draft restored: {} chars", text.len());
                                c.set_draft(text);
                            }
                            SignalToUI::set_ui_signal();
                        });
                    }
                }
                let active = screens::drafts::active_key(&conv);
                let current = conv.ui_ref().lock().unwrap().draft();
                if let Some(next) = screens::drafts::follow(active.as_deref(), &current) {
                    conv.set_draft(next);
                }
            }
        }
        let store_draft = { self.bridge.lock().unwrap().ui.lock().unwrap().draft() };
        if self.composer_synced.as_deref() != Some(store_draft.as_str()) {
            if store_draft.is_empty() && self.composer_synced.is_none() {
                // Initial state: the authored empty text is already right.
                self.composer_synced = Some(store_draft);
            } else {
                self.view
                    .text_input(cx, &[live_id!(i0_composer_0)])
                    .set_text(cx, &store_draft);
                self.composer_synced = Some(store_draft);
            }
        }
        // Validation 330786aa: the composer mounts only once a layout has
        // measured the module — against the default desktop geometry a phone's
        // first layout (desktop -> phone density) re-mounted it, and the
        // first prompt typed after launch vanished.
        if conv_layout::measured() {
            let composer = {
                let mut cache = std::mem::take(&mut self.cache);
                let c = cache
                    .lower(&bridge, components::ItemKind::Composer, 0, None)
                    .unwrap_or_default();
                self.cache = cache;
                c
            };
            // Card #21f item 1b: while a turn runs the SAME dock is the STOP control
            // (atlas conversation-08 `stop2`, a white 12×12 rounded square on the flat
            // black disc). A1: the fluid composer carries BOTH glyphs and the host
            // shows one — the old DSL swap (send.svg -> stop.svg) changed the mount
            // string, so every turn start/end REMOUNTED the composer and replaced
            // the TextInput the person was typing in.
            let composer_splash = self.view.splash(cx, ids!(composer_splash));
            // What a re-mount would take from someone typing: the TextInput's
            // own text (ahead of the synced draft by any keystroke this frame),
            // its caret and the focus.
            let held = {
                let input = self.view.text_input(cx, &[live_id!(composer_splash), live_id!(i0_composer_0)]);
                (input.text(), input.cursor(), input.key_focus(cx))
            };
            let before = self.mounts.mounted_dsl(&composer_splash);
            let mounted = self.mounts.mount(cx, &composer_splash, &composer);
            match &mounted {
                Err(e) => makepad_widgets::log!("[octoscode] composer mount: {e}"),
                // #32h TOP: one line per REAL remount — the per-key typing test
                // asserts this fires only at the initial mount, never per char.
                Ok(true) => {
                    match before {
                        // Validation 330786aa: name what changed (the seats'
                        // labels once re-mounted it under someone typing).
                        Some(old) => makepad_widgets::log!(
                            "[octoscode] composer remounted: {}",
                            mount::first_difference(&old, &composer)
                        ),
                        None => makepad_widgets::log!("[octoscode] composer remounted"),
                    }
                    // A1: a remount (density, theme, language) replaces the
                    // TextInput — carry what it held over: the text, then the
                    // focus and the caret once the new one is drawn (validation
                    // 330786aa: the first prompt typed after launch vanished).
                    let (text, cursor, focused) = held;
                    let draft = if text.is_empty() { self.composer_synced.clone().unwrap_or_default() } else { text };
                    if !draft.is_empty() {
                        self.view
                            .text_input(cx, &[live_id!(composer_splash), live_id!(i0_composer_0)])
                            .set_text(cx, &draft);
                    }
                    if focused {
                        self.composer_refocus = Some((cursor, std::time::Instant::now()));
                        SignalToUI::set_ui_signal();
                    }
                }
                Ok(false) => {}
            }
            self.sync_composer_seats(cx, matches!(mounted, Ok(true)));
            self.composer_refocus_tick(cx);
        }
        // A10 — the web's `TurnStopButton` states on the same control:
        // Stop (black), Starting… / Stopping… (inert, greyed), no Stop when
        // the server offers no interrupt (the arrow queues a typed draft).
        let (stop, drafted) = {
            let b = self.bridge.lock().unwrap();
            let (active, draft) = {
                let ui = b.ui.lock().unwrap();
                (ui.active_turn(), ui.draft())
            };
            let stop = if composer_live {
                screens::board3::seats::stop_state(&b.store, active.as_deref())
            } else {
                screens::board3::seats::StopState::Idle
            };
            (stop, !draft.trim().is_empty())
        };
        use screens::board3::seats::StopState;
        let (send_icon, stop_icon, busy, control) = match stop {
            StopState::Idle => (true, false, false, true),
            StopState::Stop => (false, true, false, true),
            StopState::Starting | StopState::Stopping => (false, true, true, true),
            StopState::Unavailable => (true, false, false, drafted),
        };
        self.view
            .widget(cx, &[live_id!(composer_splash), live_id!(composer_send_icon)])
            .set_visible(cx, send_icon);
        self.view
            .widget(cx, &[live_id!(composer_splash), live_id!(composer_stop_icon)])
            .set_visible(cx, stop_icon);
        self.view
            .widget(cx, &[live_id!(composer_splash), live_id!(composer_stop_busy)])
            .set_visible(cx, busy);
        if crate::desk::active() {
            // A Mac's default button is off until it would do something, and
            // under a sheet, whose default is the only one.
            let settings_open = {
                let b = self.bridge.lock().unwrap();
                let open = b.ui.lock().map(|u| u.settings_open()).unwrap_or(false);
                open
            };
            let off = send_icon && (!drafted || sheet_is_up(settings_open));
            self.view
                .widget(cx, &[live_id!(composer_splash), live_id!(composer_send_off)])
                .set_visible(cx, off);
            self.view
                .widget(cx, &[live_id!(composer_splash), live_id!(composer_send_veil)])
                .set_visible(cx, off);
        }
        self.view
            .widget(cx, &[live_id!(composer_splash), live_id!(i0_composer_5)])
            .set_visible(cx, control);
        self.sync_seats(cx);
        // #29d — the Stage C screens (board 2.8/2.11/2.12) mount into the review
        // column's temporary slot while #28e's shell (drawer + palette overlay)
        // is pending. OCTOSCODE_SCREEN=palette|error|loading names one; unset
        // leaves the screen exactly as before this card. The mount cache
        // compares the DSL string, so live-slot flips repaint exactly once.
        // A3 (board 12): read the active session's driver record once per
        // session when the server advertises `session/driver/get` (the web's
        // driver-inventory read, driver-inventory-snapshot.ts), and record a
        // FOREIGN holder for the held banner (seat-holder.ts:18-29).
        {
            let (store, conv) = {
                let b = self.bridge.lock().unwrap();
                (b.store.clone(), b.conv.clone())
            };
            let active = store.active_session();
            // A21 — only once the server's methods are known: the window
            // switches to a Session as its open GOES OUT (A19b), and the
            // methods arrive with the open's reply; latching the probe in
            // between skipped it for good (measured: active=a8:main,
            // 0 methods — no `session/driver/get`, no holder word).
            let methods_known = !store.domains.config.supported_methods().is_empty();
            if active.is_some() && active != self.chrome.driver_probe && methods_known {
                self.chrome.driver_probe = active.clone();
                let advertised = store
                    .domains
                    .config
                    .supported_methods()
                    .iter()
                    .any(|m| m == "session/driver/get");
                if let (true, Some(rt), Some(conv), Some(sid)) =
                    (advertised, self.runtime.as_ref(), conv, active)
                {
                    // A7: the same read also records the seat plan's
                    // observation (`Conversation::refresh_seat`).
                    rt.spawn(async move { conv.refresh_seat(&sid).await });
                }
            }
        }
        // A3: the Model row and the new-chat defaults strip name the profile's
        // selected model — read the profile once per connection when the
        // store has no model list yet (the read `screens::models::refresh`
        // performs; before the chrome it ran only behind a dev flag).
        {
            let (store, conv) = {
                let b = self.bridge.lock().unwrap();
                (b.store.clone(), b.conv.clone())
            };
            let session = store.active_session();
            let generation = conv.as_ref().map_or(0, |c| c.generation());
            // On a desktop the read follows each open: an open empties the list,
            // another session's or this one's again (a refused new chat's Try Again).
            if (!self.chrome.models_requested
                || (crate::desk::active()
                    && (self.chrome.models_session != session || self.chrome.models_generation != generation)))
                && store.is_live()
                && store.domains.profile.llm_models().is_empty()
            {
                if let (Some(rt), Some(conv)) = (self.runtime.as_ref(), conv) {
                    self.chrome.models_requested = true;
                    self.chrome.models_session = session;
                    self.chrome.models_generation = generation;
                    rt.spawn(async move {
                        match screens::models::refresh(&conv, &conv.store).await {
                            Ok(n) => makepad_widgets::log!("[octoscode] chrome: {n} profile reads folded"),
                            Err(e) => makepad_widgets::log!("[octoscode] chrome profile reads: {e}"),
                        }
                        SignalToUI::set_ui_signal();
                    });
                }
            }
        }
        // A25: attention (use-attention.ts:65-96) — the selected Session's
        // turns through the tracker; a turn that needs the person while the
        // window is not focused posts one OS notice (General > Desktop
        // notifications opted in), replacing the previous one.
        {
            let (store, ui) = {
                let b = self.bridge.lock().unwrap();
                (b.store.clone(), b.ui.clone())
            };
            // A25: the SELECTED Session's live turn (A22: per Session); the
            // background records' turns come from their own queues.
            let live_turn = store.active_session().and_then(|s| ui.lock().ok().and_then(|u| u.live_turn_in(&s)));
            attention::observe(cx, &store, live_turn);
        }
        // A3: `+ Add workspace` opens the workspace picker (the web's
        // "Add workspace", ProductSidebar.tsx:578 -> App.tsx onAddWorkspace ->
        // NewSessionWorkspacePicker view "add"). #A2: board 1's native folder
        // browser over its picker (`screens::board1` "b1.open.add").
        if screens::sidebar::take_add_request() {
            makepad_widgets::log!("[octoscode] dock: folder browser (workspace.add)");
            // The web collapses the compact drawer first (App.tsx:2318-2321).
            screens::sidebar::set_drawer_open(false);
            self.perform_board1(cx, "b1.open.add", None);
        }
        if let Some(which) = self.docked_screen() {
            // #28e6: connect is NOT mounted here — on first run it mounts
            // into THIS dock via the !live path (below); the other two setup
            // screens have no home yet. The handler keeps the #29d screens.
            let screen_splash = self.view.splash(cx, ids!(screen_splash));
            // #A2: the board-1 surface an env name opened (performed below,
            // once the ladder's borrows are released).
            let mut board1_env: Vec<screens::board1::Work> = Vec::new();
            let store = { self.bridge.lock().unwrap().store.clone() };
            // #M1: `models::lower` needs a `Ctx` (store + the flow's UI state).
            // The bridge carries both, and the bridge lock must be released
            // before the mount arms run, so clone the `ui` handle here — the
            // same `b.ui.clone()` the mounted screens already use (lib.rs:1520).
            let ui = { self.bridge.lock().unwrap().ui.clone() };
            // #30e — OCTOSCODE_THEME seeds the preference (system default),
            // and the theme-wired card names lower through screens::theme,
            // which selects the dark Stage B card or its light twin by the
            // CURRENT resolved preference. Unset theme = system = dark set,
            // byte-identical to the pre-#30e behaviour for palette|error|
            // loading names.
            if let Ok(pref) = std::env::var("OCTOSCODE_THEME") {
                screens::theme::set_preference(&pref);
            }
            // #32f item 1: the design tree roots in the app's OWN writable
            // storage — the host hands the files dir over here, before any
            // design read can trigger design::root() (HOME is usually unset
            // in an app process and temp_dir is unwritable on Android).
            if let Some(files) = cx.get_data_dir() {
                crate::design::set_host_dir(Some(files));
            }
            // #M1: the models/skills/context cards (setup-07 Model settings,
            // setup-09 Context panel, setup-10 Skills). These three had
            // handlers wired (refresh/owns/perform) but `models::lower` had
            // 0 call sites, so every skills/models/context row was
            // production-path yet user-UNREACHABLE — RULES 3's "exists but
            // nobody can get there". Mounted here, reusing the existing
            // accepted Stage-B cards; no new design.
            let lowered = if screens::models::card_for(&which).is_some() {
                let ctx = bindings::Ctx::new(&store, &ui);
                screens::models::lower(&which, &ctx)
            } else if screens::board3::card_for(&which).is_some() {
                // D3b — board-3 screens 5-8 mount where the web opens them.
                screens::board3::lower(&which)
            } else if screens::theme::card_for(&which).is_some() {
                screens::theme::lower(&which, &store)
            } else if screens::settings::is_screen(&which) {
                // #D2b: board 2's settings cards (the design record; the
                // product Settings is the native chrome).
                screens::settings::lower(&which)
            } else if let Some(screen) = screens::autonomy::Screen3::from_env() {
                // #P4e1c — the autonomy cards (autonomy-03/04/05: Goal, Loops,
                // Monitors). Before this the ONLY caller of
                // `autonomy::lower_screen` was the capture example
                // (`examples/screen_shot_autonomy.rs:223`): the module's whole
                // action table was live, but no user could reach any of it.
                // The web shows all three in ONE dialog as three stacked
                // sections (`AutonomyPanel.tsx:105` <h2>, then :114-115 Goal,
                // :235-236 Loops, :335-336 Monitors — no tabs), so there is no
                // tab bar to build; the three cards ARE the three sections.
                let st = screens::autonomy::state_snapshot();
                let dsl = match screens::autonomy::lower_screen(screen, &st) {
                    Ok(dsl) => dsl,
                    Err(e) => {
                        // The enclosing `if/else` is a value expression, not a
                        // fallible function body, so this arm yields the same
                        // shape rather than a `?`.
                        makepad_widgets::log!("[octoscode] autonomy mount: {e}");
                        return;
                    }
                };
                // The goal card's Pause/Stop are real Buttons, but their atlas
                // bounds drifted 4px/16px from the placements this card renders
                // — far past taps::POS_TOLERANCE — so the shared
                // `service-actions` path wires nothing. Wire them at the card's
                // OWN placements, and publish the unwireable controls in the
                // log so a control that is drawn but not clickable is recorded
                // rather than silently dead (the #35a defect class).
                let (dsl, report) = if screen == screens::autonomy::Screen3::Goal {
                    screens::taps::wire_events_at(&dsl, &screens::autonomy::goal_controls())
                } else {
                    (dsl, Vec::new())
                };
                let dead: Vec<&str> = report
                    .iter()
                    .filter(|(_, _, ok)| !ok)
                    .map(|(name, _, _)| name.as_str())
                    .collect();
                if !dead.is_empty() {
                    ::log::warn!(
                        "octoscode: autonomy {:?}: {} control(s) drawn but not clickable: {:?}",
                        screen,
                        dead.len(),
                        dead
                    );
                }
                Ok(dsl)
            } else if phase4_screen(&which).is_some() || which == "picker" {
                // #A2: board 1 (p4-01..09, and the picker that opens the
                // browser) mounts in its OWN dock as native views
                // (`screens::board1`), not here: the env name only OPENS that
                // surface in that state, once — the real entries are clicks.
                // This dock stays empty (and hidden, see sync_chrome).
                board1_env = screens::board1::open_from_env(&which);
                Ok(String::new())
            } else if screens::sidebar::card_for(&which).is_some() {
                // #D2a: board 2's sidebar half (screens 1-5). Without this arm
                // the five phase4n2 cards were reachable from NO mount path, so
                // per RULES §3 the 13 actions existed only in tests.
                screens::sidebar::lower(&which)
            } else {
                crate::screens::palette::lower_screen(&which, &store)
            };
            // #35b item 1: publish the mounted card's wired taps BEFORE the
            // mount, so the Event::Actions loop routes them. setup-08/11/12's
            // buttons carried no on_click at all before #35b, so they were
            // dead in the real app (the #35a audit: error.reload clicked to
            // nothing). Lowering twice is cheap and the mount cache dedupes.
            if let Ok(dsl) = &lowered {
                self.screen_taps = screens::taps::wired_taps(dsl)
                    .into_iter()
                    .map(|(n, e)| (LiveId::from_str(&n), e))
                    .collect();
            }
            let r = match lowered {
                Ok(dsl) => self.mounts.mount(cx, &screen_splash, &dsl),
                Err(e) => Err(e),
            };
            if let Err(e) = r {
                makepad_widgets::log!("[octoscode] screen mount: {e}");
            }
            for work in board1_env {
                self.perform_board1_work(cx, work);
            }
        }
        // #M2 — MOUNT the fleet card (autonomy-06). This is the call the card is
        // about: before it, `screens::fleet::lower` had ZERO call sites, so the
        // authored peers card was never evaluated into the live view tree even
        // though its handlers were already routed (`fleet::is_action` above ->
        // `resolve` -> `spawn` -> the production client).
        //
        // Shape copied from the docked review card (the `open` gate + env
        // override), NOT from a new design: it reuses the authored
        // `design/stage-b/autonomy/cards/autonomy-06` card as-is.
        //
        // The open gate: `OCTOSCODE_CHROME=fleet` is the deterministic
        // headless-capture opener (the same contract as review/settings/palette
        // — a headless run cannot click a toggle). There is no user tap for it
        // YET, so the card is reachable by that env but not by hand; that limit
        // is recorded in the matrix evidence rather than claimed as a click.
        //
        // Taps need no new wiring: the lowered card's `on_click: || { NAV(t: …) }`
        // handlers are published into `screen_taps` by the same
        // `taps::wired_taps` pass the screen dock uses, and `taps::owner_of`
        // routes them to `fleet::is_action`. So mounting is sufficient to make
        // the row controls live.
        {
            let fleet_open = chrome_env().3;
            self.view.widget(cx, ids!(fleet_dock)).set_visible(cx, fleet_open);
            if fleet_open {
                let dsl = {
                    let b = self.bridge.lock().unwrap();
                    let ctx = bindings::Ctx::new(&b.store, &b.ui);
                    screens::fleet::lower("autonomy-06", &ctx)
                };
                match dsl {
                    Ok(dsl) => {
                        let fleet_splash = self.view.splash(cx, ids!(fleet_splash));
                        if let Err(e) = self.mounts.mount(cx, &fleet_splash, &dsl) {
                            makepad_widgets::log!("[octoscode] fleet mount: {e}");
                        }
                    }
                    Err(e) => makepad_widgets::log!("[octoscode] fleet lower: {e}"),
                }
            }
        }
        // A4 — mount the open board-3 dialog (or hide its dock). The frame is
        // the module's own laid-out rect, so the dialog sizes like the web's
        // `min(<max>px, 100%)` card on the desktop window AND a phone.
        // A9: each surface syncs under its own boundary (a5/a4/a9 surfaces).
        self.a9_guarded(cx, a9_host::Guard::Board3);
        // A6 — the conversation surfaces (takeovers, plan card, Trajectory,
        // task detail, the header tabs).
        self.sync_surfaces(cx);
        // A7: the queued chip / recovery notice / peer row + draft recovery.
        self.sync_composer_extras(cx);
        // A29: the active Session's /btw aside above its composer.
        self.sync_aside(cx);
        // A12 — the connection banner (after the surfaces: an outage hides
        // the takeover the surfaces just placed).
        self.sync_link(cx);
        // A9 — the open A9 surface (Activity).
        self.a9_guarded(cx, a9_host::Guard::A9);
        // #28e4 item 2: the first-run card area mounts the REAL board-2
        // Connect screen (setup-01, #29a) — `screens::connect::lower_screen`
        // lowers the authored Stage B card with the ConnectUi copies applied,
        // so the label contrast is the design's own and Connect routes for
        // real (`screens::connect::is_action` -> `resolve`, handled in this
        // file's action path). The mount cache dedupes, so this is cheap
        // while the first run is showing.
        // #28e6: on first run the dock IS the card area — it mounts the REAL
        // board-2 Connect screen (setup-01, #29a) via
        // `screens::connect::lower_screen` (ConnectUi copies applied; Connect
        // routes for real via `is_action` -> `resolve` in the action path).
        // The approved swap probe (73ec4a2 + e53d5ec; /snap + PNG under
        // tmp/28e-evidence/28e6-*) proved every first-run-shaped slot
        // mis-seats the measured DSL to 133x700 while the dock seats and
        // renders it — so first-run mounts through the dock.
        // A21 — the connection authenticated (its socket is up): the tab may
        // restore it at the next launch (`App.tsx:848-852`).
        {
            let b = self.bridge.lock().unwrap();
            if let Some(conv) = b.conv.as_ref() {
                let state = b.store.connection();
                if b.store.is_live() || state == "Handshaking" || state == "ReplayApplying" {
                    screens::bootstrap::note_authenticated(&conv.endpoint());
                }
            }
        }
        // A12: a retained outage keeps the shell (no Connect card).
        let live = { self.bridge.lock().unwrap().store.keeps_shell() };
        if live {
            self.pin_server_in_use();
        }
        // A docked OCTOSCODE_SCREEN owns `screen_splash` (mounted above); the
        // setup names (connect / connect_failed / onboarding) fall through to
        // the first-run card, as before.
        let docked_env = std::env::var("OCTOSCODE_SCREEN")
            .map(|v| !v.is_empty() && !matches!(v.as_str(), "connect" | "connect_failed" | "onboarding"))
            .unwrap_or(false);
        if !live && !docked_env {
            self.mount_connect_card(cx);
        }
        // A3 (board 2): the sidebar's "New chat" row is native chrome
        // (chrome.rs `sb_new_chat`); the #16 `new-chat` component mount that
        // lived here is retired with its slot.
        // A5 — the open dialog (screens::dialog), re-lowered with the live
        // store; the mount cache remounts only when its DSL changed.
        self.a9_guarded(cx, a9_host::Guard::Dialog);
        self.sync_chrome(cx);
        // A30 — the sidebar peer dock, once the chrome settled the seat.
        self.sync_peer_dock(cx);
        // A26 — the error toasts, once every dock's visibility is settled.
        self.sync_toasts(cx);
        // A Mac sheet's list: once laid out, its scroll area ends on a row.
        if crate::desk::active() {
            use screens::board3::ui;
            if screens::board3::host::open_dialog().is_none() {
                ui::forget_row_edge(ui::B3_IDS.scroll);
            }
            if screens::dialog::current().is_none() {
                ui::forget_row_edge("dialog_scroll");
            }
            let pending = ui::row_edges_pending();
            if pending != self.row_edge_seen {
                self.row_edge_seen = pending;
                self.row_edge_tries = 0;
            }
            if !self.row_edge_seen.is_empty() && self.row_edge_tries < 12 {
                self.row_edge_frame = cx.new_next_frame();
            }
        }
        ::log::info!("[octoscode] {text} | sessions: {sessions}");
    }

    /// A Mac sheet's list ends its scroll area on a row: measured once per list
    /// and room, a row the edge cuts (not the first) caps the area at its top,
    /// which the next lowering applies. True when a cap took something off.
    fn end_scroll_on_a_row(&mut self, cx: &mut Cx) -> bool {
        use screens::board3::ui;
        let mut changed = false;
        for edge in ui::row_edges_pending() {
            let r = self.view.widget(cx, &[LiveId::from_str(&edge.scroll)]).area().rect(cx);
            if r.size.y <= 0.0 {
                continue;
            }
            let (top, bottom) = (r.pos.y, r.pos.y + r.size.y);
            let mut cap = edge.room;
            for i in 0..edge.rows {
                let rr = self.view.widget(cx, &[LiveId::from_str(&format!("{}{i}", edge.prefix))]).area().rect(cx);
                if rr.size.y > 0.0 && rr.pos.y < bottom - 1.0 && rr.pos.y + rr.size.y > bottom + 1.0 {
                    if i > 0 && rr.pos.y > top {
                        cap = (rr.pos.y - top).floor();
                    }
                    break;
                }
            }
            makepad_widgets::log!("[octoscode] sheet list {}: {} rows, room {}, ends at {cap}", edge.scroll, edge.rows, edge.room);
            ui::set_row_edge(&edge, cap);
            changed |= cap < edge.room;
        }
        if !ui::row_edges_pending().is_empty() {
            self.row_edge_tries = self.row_edge_tries.saturating_add(1);
            if self.row_edge_tries < 12 {
                self.row_edge_frame = cx.new_next_frame();
            }
        }
        changed
    }

    /// A4 — mount the open board-3 dialog into `board3_splash` (the mount
    /// cache dedupes an unchanged DSL), publish its taps through the shared
    /// `taps::wired_taps` path, and apply the inputs' live visibility.
    /// A7 — the composer dock's extras from the turn controller (the queued
    /// chip, the recovery notice, the read-only peer row), and draft
    /// recovery: parked not-sent text, else the Session's saved unsent text,
    /// enters an EMPTY composer (never dispatched).
    fn sync_composer_extras(&mut self, cx: &mut Cx) {
        let (store, ui, conv) = {
            let b = self.bridge.lock().unwrap();
            (b.store.clone(), b.ui.clone(), b.conv.clone())
        };
        let session = store.active_session().filter(|_| store.is_live());
        let extras = match &session {
            None => fluid::ComposerExtras::default(),
            Some(session) => {
                {
                    let mut u = ui.lock().unwrap();
                    if u.draft().trim().is_empty() {
                        // A22 row 216 — the record's next restore, whole and
                        // in order (`consumeRestore`, session-composer-drafts.ts
                        // :148-166); A7's text-only park is its predecessor.
                        let returned = conv
                            .as_ref()
                            .and_then(|c| screens::composer_drafts::consume_restore(c, session))
                            .or_else(|| u.take_parked_restore(session));
                        if let Some(text) = returned {
                            makepad_widgets::log!("[octoscode] composer: not-sent text returned ({} chars)", text.chars().count());
                            u.set_draft_inner(text);
                        } else if self.drafts_restored_for.as_deref() != Some(session.as_str()) {
                            if let Some(text) = drafts::load(session) {
                                makepad_widgets::log!(
                                    "[octoscode] composer: unsent draft restored ({} chars, not sent)",
                                    text.chars().count()
                                );
                                u.set_draft_inner(text);
                            }
                        }
                    }
                }
                self.drafts_restored_for = Some(session.clone());
                let composer = &store.domains.composer;
                let snap = composer.snapshot(session);
                use octoscode_store::domains::composer::RecoveryPhase;
                fluid::ComposerExtras {
                    queued: snap.pending.len(),
                    send_now: composer.can_send_pending_now(session),
                    queue_draft: snap.active.is_some() && conv.as_ref().is_some_and(|c| !c.ui().lock().unwrap().draft().trim().is_empty()),
                    steer: conv.as_ref().is_some_and(|c| c.can_steer()) && composer.can_steer_now(session),
                    recovery: composer.recovery(session).map(|r| {
                        match r.phase {
                            RecoveryPhase::Checking => "checking",
                            RecoveryPhase::Unknown => "unknown",
                            RecoveryPhase::Unavailable => "unavailable",
                            RecoveryPhase::Error(_) => "error",
                        }
                        .to_owned()
                    }),
                    peer_readonly: screens::peers::readonly_slug(&store, session),
                    seat_status: seat::status(session),
                    // n12g (E10 3): what a desktop's + attached to the next message.
                    attachments: if crate::desk::active() {
                        use screens::media::DraftStatus;
                        screens::media::drafts_for_session(session)
                            .map(|d| d.entries())
                            .unwrap_or_default()
                            .into_iter()
                            .map(|e| fluid::AttachmentChip {
                                detail: match e.status {
                                    DraftStatus::Uploading => i18n::tr("Uploading…").to_owned(),
                                    DraftStatus::Error => i18n::tr("Couldn’t upload").to_owned(),
                                    DraftStatus::Selected | DraftStatus::Ready => crate::desk::file_size(e.bytes),
                                },
                                failed: e.status == DraftStatus::Error,
                                path: screens::board3::host::image_path(&e.id),
                                name: e.name,
                            })
                            .collect()
                    } else {
                        Vec::new()
                    },
                }
            }
        };
        let dsl = screens::theme::retint_dsl(&fluid::composer_extras(&extras, &conv_layout::current()));
        let splash = self.view.splash(cx, ids!(queue_splash));
        match self.mounts.mount(cx, &splash, &dsl) {
            Err(e) => makepad_widgets::log!("[octoscode] composer extras mount: {e}"),
            Ok(true) => makepad_widgets::log!(
                "[octoscode] composer extras: {} queued, steer={}, recovery={:?}, peer={:?}",
                extras.queued,
                extras.steer,
                extras.recovery,
                extras.peer_readonly
            ),
            Ok(false) => {}
        }
        // A focused peer is a read-only watch surface: the editable composer
        // is replaced by the status row (`ComposerInput.tsx:255-265`). A6: an
        // approval / question takeover replaces it too (`App.tsx:2759-2826`).
        let takeover = screens::surfaces::takeover(&store).is_some();
        self.view
            .widget(cx, ids!(composer_row))
            .set_visible(cx, extras.peer_readonly.is_none() && !takeover);
    }

    /// A29 — mount the ACTIVE Session's `/btw` aside (screens/btw.rs) above
    /// its composer, bounded to min(50 % of the window, 480 px); hidden while
    /// the Session holds none. The mount cache remounts only on a change.
    fn sync_aside(&mut self, cx: &mut Cx) {
        let store = { self.bridge.lock().unwrap().store.clone() };
        let shell_h = self.view.area().rect(cx).size.y;
        let h = if shell_h > 0.0 { shell_h } else { self.window_h };
        let dsl = if store.keeps_shell() {
            screens::btw::lower(&store, &conv_layout::current(), h)
        } else {
            String::new()
        };
        // Whether the transcript follows its newest row BEFORE the dock
        // changes height (either of the last two draws: a growing list
        // alternates a growth draw and its tail correction).
        let list = self.view.portal_list(cx, ids!(timeline_list));
        let at_end = list.is_at_end() || self.tail_seen.iter().any(|b| *b);
        self.view.widget(cx, ids!(aside_row)).set_visible(cx, !dsl.is_empty());
        if dsl.is_empty() {
            self.tail_hold = None;
        }
        let splash = self.view.splash(cx, ids!(aside_splash));
        match self.mounts.mount(cx, &splash, &screens::theme::retint_dsl(&dsl)) {
            Err(e) => makepad_widgets::log!("[octoscode] aside mount: {e}"),
            Ok(true) => {
                // The dock grew or shrank: a transcript that was following
                // its newest row keeps following it while the panel shows
                // (measured: mounting the panel left the main turn's live
                // rows under the dock).
                if !dsl.is_empty() && (at_end || self.tail_hold.is_some()) {
                    if self.tail_hold.is_none() {
                        self.tail_hold = Some(list.user_scroll_travel());
                    }
                    self.follow_latest(cx);
                }
                let state = store
                    .active_session()
                    .and_then(|s| store.domains.btw.get(&s))
                    .map(|a| screens::sessions::aside_state_word(Some(&a)))
                    .unwrap_or("hidden");
                makepad_widgets::log!("[octoscode] aside panel: {state}");
            }
            Ok(false) => {}
        }
    }

    /// A7 — the §8 facts, read structurally from the live tree: the key focus
    /// sits in one of the app's text-entry controls (the composer, the
    /// palette search, a mounted card's or dialog's field), and whether a
    /// modal surface is open (board 1 / board 3 / the A5 dialogs, Settings,
    /// the command palette).
    fn shortcut_facts(&mut self, cx: &mut Cx) -> screens::keys::ShortcutFacts {
        let mut inputs: Vec<WidgetRef> = vec![
            self.view.widget(cx, &[live_id!(composer_splash), live_id!(i0_composer_0)]),
            self.view.widget(cx, ids!(palette_search)),
        ];
        for (id, _) in self.b3_inputs.clone() {
            inputs.push(self.view.widget(cx, &[live_id!(board3_splash), id]));
        }
        for (id, _) in self.connect_inputs.clone() {
            inputs.push(self.view.widget(cx, &[live_id!(screen_splash), id]));
        }
        let target_is_text_input = inputs.iter().any(|w| !w.is_empty() && w.key_focus(cx));
        let (settings, palette) = {
            let b = self.bridge.lock().unwrap();
            let u = b.ui.lock().unwrap();
            (u.settings_open(), u.palette_open())
        };
        let in_dialog = screens::board1::is_open()
            || screens::board3::host::is_open()
            || screens::dialog::current().is_some()
            || settings
            || palette;
        screens::keys::ShortcutFacts { target_is_text_input, in_dialog }
    }

    /// A field in the open sheet holds the keyboard.
    fn sheet_field_focused(&mut self, cx: &mut Cx) -> bool {
        self.b3_inputs.clone().iter().any(|(id, _)| self.view.text_input(cx, &[live_id!(board3_splash), *id]).key_focus(cx))
    }

    /// A palette opened from the keyboard types in its own field, and closing it
    /// gives the keyboard back to the composer. While the composer's slash draft
    /// drives the palette, the composer keeps the keyboard.
    fn palette_keyboard(&mut self, cx: &mut Cx) {
        let (open, slash) = {
            let b = self.bridge.lock().unwrap();
            let u = b.ui.lock();
            u.map(|u| (u.palette_open(), u.draft().starts_with('/'))).unwrap_or((false, false))
        };
        let field = self.view.widget(cx, ids!(palette_search));
        if open && !slash {
            if !field.key_focus(cx) {
                self.view.text_input(cx, &[live_id!(palette_search)]).set_text(cx, "");
                screens::palette::set_query("");
                self.fit_palette_list(cx);
                self.palette_refocus = true;
            }
        } else if !open {
            let had_keyboard = field.key_focus(cx);
            self.view.text_input(cx, &[live_id!(palette_search)]).set_text(cx, "");
            if had_keyboard {
                screens::palette::set_query("");
                self.view.widget(cx, &[live_id!(composer_splash), live_id!(i0_composer_0)]).set_key_focus(cx);
            }
        }
    }

    /// Return on a Mac sheet with a blue default: its Done, or a safe question's
    /// answer, unless one of its fields holds the keyboard. Whether it answered.
    fn sheet_return(&mut self, cx: &mut Cx) -> bool {
        // A first-run window's alert or empty state: its blue button.
        if let Some(go) = self.first_run_default.clone() {
            let live = { self.bridge.lock().unwrap().store.keeps_shell() };
            if !live && !screens::board1::is_open() && screens::dialog::current().is_none() {
                self.perform_action(cx, &go, 0);
                self.sync_labels(cx);
                return true;
            }
        }
        if screens::dialog::current().is_some() && screens::dialog::pending_confirm().is_some() {
            self.perform_action(cx, screens::dialog::ACTION_CONFIRM, 0);
            return true;
        }
        if screens::activity::showing_list() && !screens::surfaces::detail_open() {
            if self.view.text_input(cx, &[live_id!(a9_act_search)]).key_focus(cx) {
                return false;
            }
            self.a9_escape(cx);
            return true;
        }
        let settings_open = {
            let b = self.bridge.lock().unwrap();
            let open = b.ui.lock().map(|u| u.settings_open()).unwrap_or(false);
            open
        };
        if settings_open && !settings_covered() {
            self.perform_action(cx, "settings.panel.close", 0);
            self.sync_chrome(cx);
            self.view.redraw(cx);
            return true;
        }
        use screens::board3::host;
        let owned = screens::dialog::current().is_some()
            || screens::surfaces::detail_open()
            || host::open_dialog().is_some_and(|d| d != host::Dialog::Fleet);
        if !owned {
            return false;
        }
        let Some((event, fields)) = screens::board3::ui::sheet_done() else {
            return false;
        };
        if fields.iter().any(|f| self.view.text_input(cx, &[LiveId::from_str(f)]).key_focus(cx)) {
            return false;
        }
        let (base, row) = screens::taps::split_row(&event);
        self.perform_action(cx, base, row.unwrap_or(0));
        self.sync_labels(cx);
        true
    }

    /// A7 — one of the composer extras' controls (fluid.rs `composer_extras`).
    fn composer_extra_tap(&mut self, which: &str) {
        let (store, conv) = {
            let b = self.bridge.lock().unwrap();
            (b.store.clone(), b.conv.clone())
        };
        let (Some(rt), Some(conv)) = (self.runtime.as_ref(), conv) else { return };
        let session = conv.session_id();
        makepad_widgets::log!("[octoscode] composer extra: {which}");
        match which {
            "queue_draft" => {
                rt.spawn(async move {
                    if let Err(e) = conv.queue_composer().await {
                        screens::toasts::failed(screens::toasts::Op::Send, &e.to_string());
                    }
                    SignalToUI::set_ui_signal();
                });
            }
            "send_now" => {
                rt.spawn(async move {
                    if let Err(e) = conv.send_pending_now_in(&session).await {
                        screens::toasts::failed(screens::toasts::Op::Stop, &e.to_string());
                    }
                    SignalToUI::set_ui_signal();
                });
            }
            "steer" => {
                // A22 — the chip of the Session it was tapped in.
                let s = session.clone();
                rt.spawn(async move {
                    let steered = conv.steer_queued_head_in(&s).await;
                    makepad_widgets::log!("[octoscode] steer now: {}", if steered { "sent" } else { "not admitted" });
                    SignalToUI::set_ui_signal();
                });
            }
            "remove" => {
                if let Some(head) = store.domains.composer.snapshot(&session).pending.first() {
                    let removed = conv.remove_queued_in(&session, &head.turn_id);
                    makepad_widgets::log!("[octoscode] queued prompt {} removed: {removed}", head.turn_id);
                }
            }
            // A22 — the notice of the Session it was tapped in.
            "check" => {
                let s = session.clone();
                rt.spawn(async move {
                    conv.check_turn_state_in(&s).await;
                    SignalToUI::set_ui_signal();
                });
            }
            "continue" => conv.continue_without_turn_in(&session),
            _ => {}
        }
    }

    fn sync_board3(&mut self, cx: &mut Cx) {
        let rect = self.view.area().rect(cx);
        screens::board3::host::set_frame(rect.size.x, rect.size.y);
        // The Fleet pane replaces the chat area: its left edge is the
        // conversation column's (0 when the sidebar is hidden).
        let col = self.view.widget(cx, ids!(conversation_column)).area().rect(cx);
        screens::board3::host::set_content_x(if col.size.x > 0.0 { col.pos.x - rect.pos.x } else { 0.0 });
        // A finished job's clipboard text ("Copy as Markdown") is written
        // here, on the UI thread that owns `cx`.
        if let Some(text) = screens::board3::host::take_clipboard() {
            cx.copy_to_clipboard(&text);
            makepad_widgets::log!("[octoscode] board3 clipboard: {} bytes", text.len());
        }
        let store = { self.bridge.lock().unwrap().store.clone() };
        // A4 — board-3 screen 8: the session strip above the composer.
        {
            let ui = { self.bridge.lock().unwrap().ui.clone() };
            let active_turn = ui.lock().unwrap().active_turn();
            // A10 — the Fleet's control seat targets the master's live turn.
            screens::board3::host::set_live_turn(active_turn.clone());
            // A10 — the Agents panel's spawn is idle-only.
            screens::board3::host::note_turn_busy(active_turn.is_some());
            let mode = {
                let ctx = bindings::Ctx::new(&store, &ui);
                screens::workspace::query(&ctx, "set.permission_mode")
                    .and_then(|v| v.as_str().map(str::to_owned))
            };
            // The strip shares the composer component's measured width, so the
            // two edges line up whatever width the composer lays out at.
            let composer_w = self.view.widget(cx, &[live_id!(i0_composer)]).area().rect(cx).size.x;
            // ...but never wider than the strip's own slot: on a phone the
            // composer card measured 374 in a 344 column and the strip's
            // third cell was clipped.
            let strip_row = self.strip_row_ref(cx);
            let slot_w = strip_row.widget(cx, ids!(strip_splash)).area().rect(cx).size.x;
            let strip_w = if slot_w > 0.0 && composer_w > 0.0 { composer_w.min(slot_w) } else { composer_w };
            screens::board3::host::set_strip_width(strip_w);
            // A8 — the strip stays while the connection drops: its state word
            // then reads "Reconnecting" (`App.tsx:2047-2050`), as the web's.
            let strip = if store.is_live() || store.active_session().is_some() {
                screens::board3::host::lower_strip(&store, active_turn.as_deref(), mode.as_deref())
            } else {
                String::new()
            };
            let splash = strip_row.splash(cx, ids!(strip_splash));
            if let Err(e) = self.mounts.mount(cx, &splash, &strip) {
                makepad_widgets::log!("[octoscode] strip mount: {e}");
            }
            if let Some(session) = store.active_session().filter(|_| store.is_live()) {
                if screens::board3::host::strip_status_needed(&session, &store, active_turn.as_deref()) {
                    self.board3_outcome(
                        cx,
                        screens::board3::host::Outcome::Spawn(screens::board3::host::Job::StatusRead),
                    );
                }
            }
        }
        // A4 — board-3 screen 12: Vim Normal mode keeps the composer
        // read-only (a remount rebuilds the input, so re-assert it here).
        {
            let want = screens::board3::host::vim().normal_active();
            let input = self.view.text_input(cx, &[live_id!(i0_composer_0)]);
            if input.is_read_only() != want {
                input.set_is_read_only(cx, want);
            }
        }
        // On a Mac's window the sidebar stays beside the Fleet pane, so Settings,
        // the palette, Review and the folder browser open from there: they dock
        // under the pane, which has to give way or they would only dim the
        // sidebar.
        if crate::desk::active()
            && screens::board3::host::open_dialog() == Some(screens::board3::host::Dialog::Fleet)
            && (screens::board1::is_open()
                || self.view.widget(cx, ids!(settings_dock)).visible()
                || self.view.widget(cx, ids!(review_dock)).visible()
                || self.view.widget(cx, ids!(palette_dock)).visible())
        {
            screens::board3::host::close();
        }
        let lowered = screens::board3::host::lower_open(&store);
        self.view.widget(cx, ids!(board3_dock)).set_visible(cx, lowered.is_some());
        // A10 — the Fleet pane REPLACES the chat area (FleetPane.tsx): the
        // composer under it goes too, so its hidden field and buttons can
        // never take a tap (or a phone's keyboard focus) meant for the pane.
        let fleet_open = screens::board3::host::open_dialog() == Some(screens::board3::host::Dialog::Fleet);
        let dock = self.view.widget(cx, ids!(composer_dock));
        if dock.visible() == fleet_open {
            dock.set_visible(cx, !fleet_open);
        }
        let Some(lowered) = lowered else {
            self.b3_taps.clear();
            self.b3_inputs.clear();
            // The list sheet that took the keyboard closed: the composer has it again.
            if std::mem::take(&mut self.b3_took_keys) {
                self.view.widget(cx, &[live_id!(composer_splash), live_id!(i0_composer_0)]).set_key_focus(cx);
            }
            return;
        };
        self.b3_taps = screens::taps::wired_taps(&lowered.dsl)
            .into_iter()
            .map(|(n, e)| (LiveId::from_str(&n), e))
            .collect();
        // A remount rebuilds every field: on a desktop the one being typed in
        // keeps the keyboard.
        let typing = if crate::desk::active() {
            self.b3_inputs
                .iter()
                .map(|(id, _)| *id)
                .find(|id| self.view.text_input(cx, &[live_id!(board3_splash), *id]).key_focus(cx))
        } else {
            None
        };
        self.b3_inputs = lowered
            .inputs
            .iter()
            .map(|(n, k)| (LiveId::from_str(n), k.clone()))
            .collect();
        let splash = self.view.splash(cx, ids!(board3_splash));
        // A8 — a state change remounts the dialog; keep the body's scroll
        // position when it is the SAME dialog (a toggle low in the Session
        // settings pane must not jump the pane back to its top).
        let scroll_path = [live_id!(board3_splash), live_id!(b3_scroll)];
        // The body's first child sits at `scroll_view.y - scroll` (the body has
        // no top padding), which reads the offset on every makepad the module
        // builds against.
        let keep_scroll = {
            let sv = self.view.widget(cx, &scroll_path);
            let top = sv.area().rect(cx).pos.y;
            let mut first = None;
            sv.children(&mut |_, child| {
                if first.is_none() {
                    first = Some(child.area().rect(cx).pos.y);
                }
            });
            dvec2(0.0, first.map(|y| (top - y).max(0.0)).unwrap_or(0.0))
        };
        let same_dialog = screens::board3::host::note_mounted();
        // The native clicked() path owns every board-3 tap. Do not also
        // enqueue its script callback: the action can remount this dialog before
        // that callback runs, replacing the bytecode its function refers to.
        let native_dsl = screens::taps::native_clicks_only(&lowered.dsl);
        match self.mounts.mount(cx, &splash, &native_dsl) {
            Err(e) => makepad_widgets::log!("[octoscode] board3 mount: {e}"),
            Ok(true) => {
                if same_dialog && keep_scroll.y > 0.0 {
                    screens::board3::host::set_pending_scroll(keep_scroll.y);
                }
                // A Mac's list sheet takes the keyboard (its arrows, Return, Delete)
                // from the composer it was opened from.
                if !same_dialog && crate::desk::active() && screens::board3::host::has_list() {
                    let composer = self.view.widget(cx, &[live_id!(composer_splash), live_id!(i0_composer_0)]);
                    if composer.key_focus(cx) {
                        cx.set_key_focus(Area::Empty);
                        self.b3_took_keys = true;
                    }
                }
                // A17 — the onboarding API key lives only in its masked
                // input (never in the DSL): put it back after the remount.
                for (id, text) in screens::board3::host::post_mount_texts() {
                    self.view
                        .text_input(cx, &[live_id!(board3_splash), LiveId::from_str(&id)])
                        .set_text(cx, &text);
                }
                self.b3_refocus = typing.filter(|id| self.b3_inputs.iter().any(|(i, _)| i == id));
                makepad_widgets::log!(
                    "[octoscode] board3 mounted {:?}: {} tap(s), {} input(s)",
                    screens::board3::host::open_dialog(),
                    self.b3_taps.len(),
                    self.b3_inputs.len()
                );
                // A10 — a remount rebuilds every input: when none of the
                // rebuilt inputs holds the key focus, the text IME must not
                // stay up (a phone's on-screen keyboard over the Fleet pane
                // with no field to type in). Phone only: there the pane's
                // fields are the only ones on screen (the composer is hidden
                // under the pane, the sidebar is a closed drawer), so this
                // never takes the focus from another field.
                if conv_layout::current().density == conv_layout::Density::Phone
                    && screens::board3::host::open_dialog() == Some(screens::board3::host::Dialog::Fleet)
                {
                    let focused = self.b3_inputs.iter().any(|(id, _)| {
                        self.view.text_input(cx, &[live_id!(board3_splash), *id]).key_focus(cx)
                    });
                    if !focused {
                        cx.set_key_focus(Area::Empty);
                        cx.hide_text_ime();
                    }
                }
            }
            Ok(false) => {}
        }
        self.board3_visibility(cx, &store);
    }

    /// A4 — the inputs drive row/empty-state/validation visibility WITHOUT a
    /// remount (a remount would rebuild the focused TextInput).
    fn board3_visibility(&mut self, cx: &mut Cx, store: &Store) {
        for (id, vis) in screens::board3::host::live_visibility(store) {
            self.view
                .widget(cx, &[live_id!(board3_splash), LiveId::from_str(&id)])
                .set_visible(cx, vis);
        }
        self.view.redraw(cx);
    }

    /// A4 — board-3 screen 12: one key through the composer's Vim subset
    /// (`vim::handle_key`). Normal mode keeps the composer read-only, so a
    /// plain key can never type text; the reducer's edit is written back here
    /// and mirrored into the draft (the same sync the `changed` arm does).
    fn board3_vim_key(&mut self, cx: &mut Cx, e: &KeyEvent) -> bool {
        use screens::board3::{host, vim};
        let st = host::vim();
        if !st.enabled {
            return false;
        }
        let input = self.view.text_input(cx, &[live_id!(i0_composer_0)]);
        if !input.key_focus(cx) {
            // Blur drops an unfinished operator (`ComposerInput.tsx:146-150`).
            if st.pending.is_some() {
                host::set_vim(st.cleared());
            }
            return false;
        }
        let name = vim::key_name(e.key_code, e.modifiers.shift);
        let mods = e.modifiers.control || e.modifiers.logo || e.modifiers.alt;
        let palette_open = {
            let b = self.bridge.lock().unwrap();
            let open = b.ui.lock().unwrap().palette_open();
            open
        };
        // An open palette owns ArrowUp/ArrowDown/Escape (`ComposerInput.tsx:166-180`).
        if palette_open && !mods && matches!(name.as_str(), "ArrowUp" | "ArrowDown" | "Escape") {
            host::set_vim(st.cleared());
            return false;
        }
        let text = input.text();
        let sel = input.selection();
        let key = vim::Key {
            key: name.clone(),
            composing: false,
            ctrl: e.modifiers.control,
            meta: e.modifiers.logo,
            alt: e.modifiers.alt,
        };
        let out = vim::handle_key(st, &text, sel.anchor.index, sel.cursor.index, &key);
        host::set_vim(out.state);
        let mut changed = out.state != st;
        if let Some((next, caret)) = &out.write {
            if *next != text {
                input.set_text(cx, next);
                self.bridge.lock().unwrap().ui.lock().unwrap().set_draft_inner(next.clone());
                self.composer_synced = Some(next.clone());
                changed = true;
            }
            input.set_cursor(
                cx,
                makepad_widgets::text::selection::Cursor { index: *caret, prefer_next_row: false },
                false,
            );
        }
        if input.is_read_only() != out.state.normal_active() {
            input.set_is_read_only(cx, out.state.normal_active());
        }
        if out.help {
            let _ = host::open(host::Dialog::Vim);
            changed = true;
        }
        if out.consumed || changed {
            makepad_widgets::log!(
                "[octoscode] vim {name:?} -> {:?} pending {:?} consumed {} caret {:?}",
                out.state.mode,
                out.state.pending,
                out.consumed,
                out.write.as_ref().map(|(_, c)| *c)
            );
        }
        if changed {
            self.sync_labels(cx);
        }
        out.consumed
    }

    /// A4 — a paste in Vim Normal mode: the web pastes whatever the mode
    /// (Cmd/Ctrl+V is never consumed); the read-only native input does not,
    /// so it is inserted here at the selection.
    fn board3_vim_paste(&mut self, cx: &mut Cx, te: &TextInputEvent) -> bool {
        use screens::board3::{host, vim};
        if !host::vim().normal_active() {
            return false;
        }
        let input = self.view.text_input(cx, &[live_id!(i0_composer_0)]);
        if !input.key_focus(cx) {
            return false;
        }
        let text = input.text();
        let sel = input.selection();
        let (next, caret) = vim::paste(&text, sel.anchor.index, sel.cursor.index, &te.input);
        input.set_text(cx, &next);
        input.set_cursor(
            cx,
            makepad_widgets::text::selection::Cursor { index: caret, prefer_next_row: false },
            false,
        );
        self.bridge.lock().unwrap().ui.lock().unwrap().set_draft_inner(next.clone());
        self.composer_synced = Some(next);
        makepad_widgets::log!("[octoscode] vim paste ({} bytes) in Normal mode", te.input.len());
        self.sync_labels(cx);
        true
    }

    /// A10 — open (or, when it is the open one, close) the diff review: the
    /// header's Review entry, its shortcut, and an approval's Review diff
    /// (which first names its preview, `review::set_preview_id`).
    fn toggle_diff_review(&mut self, cx: &mut Cx) {
        use screens::board3::host::{self as b3, Dialog};
        if b3::open_dialog() == Some(Dialog::DiffReview) {
            b3::close();
        } else {
            self.open_diff_review(cx);
        }
        self.view.redraw(cx);
    }

    fn open_diff_review(&mut self, cx: &mut Cx) {
        use screens::board3::host::{self as b3, Dialog};
        // One modal at a time: A5's dialogs and the palette give way.
        screens::dialog::close();
        let out = b3::open(Dialog::DiffReview);
        self.board3_outcome(cx, out);
        self.view.redraw(cx);
    }

    /// A4 — carry out what a board-3 action asked for: a transport job on
    /// the runtime (wakes the UI when the reply is folded), or a clipboard
    /// write (the host owns `cx`).
    fn board3_outcome(&mut self, cx: &mut Cx, outcome: screens::board3::host::Outcome) {
        use screens::board3::host::Outcome;
        match outcome {
            Outcome::Spawn(job) => {
                let conv = { self.bridge.lock().unwrap().conv.clone() };
                match (self.runtime.as_ref(), conv) {
                    (Some(rt), Some(conv)) => {
                        rt.spawn(async move {
                            match screens::board3::host::run(job.clone(), &conv).await {
                                Ok(s) => makepad_widgets::log!("[octoscode] board3 {job:?}: {s}"),
                                Err(e) => makepad_widgets::log!("[octoscode] board3 {job:?} failed: {e}"),
                            }
                            SignalToUI::set_ui_signal();
                        });
                    }
                    _ => {
                        screens::board3::host::job_unavailable(&job);
                        makepad_widgets::log!("[octoscode] board3 {job:?}: no connection");
                    }
                }
            }
            Outcome::Clipboard(text) => {
                cx.copy_to_clipboard(&text);
                makepad_widgets::log!("[octoscode] board3 clipboard: {} bytes", text.len());
            }
            Outcome::Close => screens::board3::host::close(),
            Outcome::Action(id) => self.perform_action(cx, &id, 0),
            Outcome::PickFiles => {
                // The platform picker, filtered to the web's four image types
                // (`attachment-drafts.ts:6-8`); the answer arrives as a
                // FileDialogAction in a later actions pass.
                cx.open_select_file_dialog(
                    FileDialog::new()
                        .set_title(i18n::tr("Choose image files").to_owned())
                        .add_filter(
                            i18n::tr("Images").to_owned(),
                            ["png", "jpg", "jpeg", "gif", "webp"].iter().map(|s| s.to_string()).collect(),
                        )
                        .set_multiple(true)
                        .set_id(live_id!(b3_images)),
                );
                makepad_widgets::log!("[octoscode] board3 image picker opened");
            }
            Outcome::Done | Outcome::Unrouted => {}
        }
    }

    /// A3 (#D2a's 0x0 root cause, fixed once): the ONE "a screen is docked"
    /// predicate — the mount arm and the dock's visibility both read it, so a
    /// mounted screen can never sit in a hidden dock. In-app docking (+ Add
    /// workspace) and the `OCTOSCODE_SCREEN` dev override share it.
    fn docked_screen(&self) -> Option<String> {
        self.chrome
            .docked
            .clone()
            .or_else(|| std::env::var("OCTOSCODE_SCREEN").ok())
            .filter(|v| chrome::screen_dockable(v))
    }

    /// A3 (board 2): perform the chrome's click intents through the one-owner
    /// tables (`screens::sidebar`, `screens::settings`, the router), one log
    /// line each — the click walk's receipts.
    /// A25 — a clicked notice names its Session: open it through the
    /// sidebar's own `thread.open` (its store index), unless it is already
    /// the open one. The platform has already brought the app forward.
    fn open_attention_session(&mut self, cx: &mut Cx, session: &str) {
        let store = { self.bridge.lock().unwrap().store.clone() };
        if store.active_session().as_deref() == Some(session) {
            makepad_widgets::log!("[octoscode] attention: notice click -> {session} (already open)");
            return;
        }
        match store.sessions().iter().position(|s| s.id == session) {
            Some(index) => {
                makepad_widgets::log!("[octoscode] attention: notice click -> open {session} (row {index})");
                self.perform_action(cx, "thread.open", index);
                self.sync_labels(cx);
                self.view.redraw(cx);
            }
            None => makepad_widgets::log!("[octoscode] attention: notice click -> {session} is not listed"),
        }
    }

    /// The store and whether Settings shows: what the chrome's presses read.
    fn chrome_inputs(&self) -> (Arc<Store>, bool) {
        let b = self.bridge.lock().unwrap();
        let open = b.ui.lock().map(|u| u.settings_open()).unwrap_or(false) || chrome_env().1;
        (b.store.clone(), open)
    }

    fn handle_chrome(&mut self, cx: &mut Cx, actions: &Actions) {
        let (store, settings_open) = self.chrome_inputs();
        let mut rt = std::mem::take(&mut self.chrome);
        let intents = rt.clicks(cx, &self.view, &store, settings_open, actions);
        self.chrome = rt;
        if intents.is_empty() {
            return;
        }
        self.apply_chrome_intents(cx, &store, intents);
    }

    /// A right-click in the window: a chat row's menu, read from the press
    /// itself (`chrome::secondary_press`). Not while a dialog holds the
    /// window: what is under it takes no press.
    fn chat_menu_press(&mut self, cx: &mut Cx, at: (f64, f64)) {
        if self.shortcut_facts(cx).in_dialog {
            return;
        }
        let (store, settings_open) = self.chrome_inputs();
        if let Some(intent) = chrome::secondary_press(cx, &self.view, &store, settings_open, at) {
            self.apply_chrome_intents(cx, &store, vec![intent]);
        }
    }

    fn apply_chrome_intents(&mut self, cx: &mut Cx, store: &octoscode_store::Store, intents: Vec<chrome::Intent>) {
        let was_renaming = screens::sidebar::renaming();
        for intent in intents {
            makepad_widgets::log!("[octoscode] chrome: {intent:?}");
            match intent {
                chrome::Intent::Action(a, i) => self.perform_action(cx, a, i),
                chrome::Intent::Menu(i, rect) => {
                    // The menu anchors under the clicked "⋯" (module-local).
                    let (ox, oy) = self.chrome.origin;
                    self.chrome.menu_anchor =
                        Some((rect.pos.x + rect.size.x - ox, rect.pos.y + rect.size.y - oy));
                    self.chrome.menu_anchor_left = rect.pos.x - ox;
                    self.perform_action(cx, "workspace.menu", i);
                }
                chrome::Intent::ChatMenu(i, (x, y)) => {
                    // The menu opens at the press (module-local).
                    let (ox, oy) = self.chrome.origin;
                    self.chrome.chat_menu_at = Some((x - ox, y - oy));
                    self.perform_action(cx, "session.menu", i);
                }
                chrome::Intent::RenameChat(t) => self.rename_chat(store, &t),
                chrome::Intent::Query(q) => {
                    screens::sidebar::set_query(&q);
                }
                chrome::Intent::RenameCommit(t) => {
                    if let Some(key) = screens::sidebar::rename_commit(&t) {
                        makepad_widgets::log!("[octoscode] sidebar rename {key:?} -> {t:?}");
                    }
                }
                chrome::Intent::OpenSettings => self.perform_action(cx, "settings.panel.open", 0),
                chrome::Intent::CloseSettings => self.perform_action(cx, "settings.panel.close", 0),
                chrome::Intent::ToggleReview => self.perform_action(cx, "review.toggle", 0),
                chrome::Intent::Sort(sort) => screens::sidebar::choose_sort(sort),
                chrome::Intent::CloseMenu => {
                    screens::sidebar::close_menu();
                    if screens::sidebar::renaming().is_some() {
                        self.perform_action(cx, "workspace.rename.cancel", 0);
                    }
                }
                chrome::Intent::CloseDock => {
                    self.chrome.docked = None;
                    makepad_widgets::log!("[octoscode] dock closed");
                }
            }
        }
        // A rename just started: seed the field with the current name, focus it.
        let now_renaming = screens::sidebar::renaming();
        if now_renaming.is_some() && now_renaming != was_renaming {
            let label = {
                let p = screens::sidebar::snapshot();
                p.last_groups
                    .iter()
                    .find(|g| Some(&g.key) == now_renaming.as_ref())
                    .map(|g| g.label.clone())
                    .unwrap_or_default()
            };
            let field = self.view.text_input(cx, ids!(sb_rename_input));
            field.set_text(cx, &label);
            if crate::desk::active() {
                // A Mac's rename in place (E7 6): the whole name selected, so
                // typing replaces it; the focus lands once the field is drawn.
                use makepad_widgets::text::selection::{Cursor, Selection};
                field.take_key_focus(cx);
                field.set_selection(cx, Selection {
                    anchor: Cursor { index: 0, prefer_next_row: false },
                    cursor: Cursor { index: label.len(), prefer_next_row: false },
                });
            } else {
                self.view.widget(cx, ids!(sb_rename_input)).set_key_focus(cx);
            }
        }
        self.sync_chrome(cx);
        self.view.redraw(cx);
    }

    /// Commit a chat rename from its row's field: `session/title.set`, the
    /// new title showing once the server keeps it; a failure keeps the old
    /// one and says why. A blank or unchanged name sends nothing.
    fn rename_chat(&mut self, store: &octoscode_store::Store, text: &str) {
        let Some((id, title)) = screens::sidebar::rename_chat_commit(store, text) else { return };
        makepad_widgets::log!("[octoscode] sidebar rename chat {id}");
        let conv = { self.bridge.lock().unwrap().conv.clone() };
        match (self.runtime.as_ref(), conv) {
            (Some(rt), Some(conv)) => {
                rt.spawn(async move {
                    let r = screens::sidebar::rename_session(&conv, &id, &title).await;
                    screens::sidebar::rename_finished(r);
                    SignalToUI::set_ui_signal();
                });
            }
            _ => screens::sidebar::rename_finished(Err("not connected".into())),
        }
    }

    /// A chat rename in its sidebar row holds the keyboard while its chat is
    /// still listed (one that left the list is abandoned, never a dead
    /// keyboard).
    fn chat_rename_owns_keys(&self) -> bool {
        let store = { self.bridge.lock().unwrap().store.clone() };
        screens::sidebar::live_rename(&store).is_some()
    }

    /// A24 — the phone's Back: the module's top surface closes exactly as
    /// the desktop's Escape closes it (the `KeyDown` arms in
    /// `handle_event`, in their order): a board-1 dialog, an A5 dialog, an
    /// A9 surface, the board-3 dialog or the Fleet pane, the task detail,
    /// then the chrome (review, menus, Settings, the drawer) and command
    /// palette. The phone
    /// shell never delivers Escape itself (`mobile_app.rs` makes it Back,
    /// `mobile_back.rs` offers it here), so before this the Fleet pane and
    /// every dialog stayed open while the phone left the app. Returns
    /// whether a surface closed; only then is Back taken.
    fn back_steps_out(&mut self, cx: &mut Cx) -> bool {
        if screens::board1::is_open() {
            let back = screens::board1::escape_action();
            self.perform_board1(cx, back, None);
            self.sync_labels(cx);
        } else if screens::dialog::current().is_some() {
            self.perform_action(cx, screens::dialog::ACTION_CLOSE, 0);
        } else if a9_host::escape_owned() {
            self.a9_escape(cx);
        } else if screens::board3::host::is_open() {
            screens::board3::host::close();
            self.sync_labels(cx);
        } else if screens::surfaces::detail_open() {
            self.perform_action(cx, "cv.detail.close", 0);
        } else if self.escape_chrome(cx) {
            return true;
        } else {
            // Back has the same ordering as desktop Escape: after higher
            // surfaces have declined it, close the command palette before
            // allowing the phone shell to leave the app. Keep the draft.
            let ui = self.bridge.lock().unwrap().ui.clone();
            let open = {
                let mut ui = ui.lock().unwrap();
                let open = ui.palette_open();
                if open {
                    ui.set_palette_open(false);
                }
                open
            };
            if !open {
                return false;
            }
            self.sync_labels(cx);
            self.view.redraw(cx);
        }
        makepad_widgets::log!("[octoscode] back: the top surface closed");
        true
    }

    /// A3: Escape closes the top-most chrome surface (the web's onEscape on
    /// every ModalSurface): the Stop dialog, the workspace menu, Settings,
    /// then the drawer. Returns whether it consumed the key.
    fn escape_chrome(&mut self, cx: &mut Cx) -> bool {
        let settings_open = {
            let b = self.bridge.lock().unwrap();
            let open = b.ui.lock().map(|u| u.settings_open()).unwrap_or(false);
            open
        };
        let review_open = {
            let b = self.bridge.lock().unwrap();
            let open = b.ui.lock().map(|u| u.review_open()).unwrap_or(false);
            open
        };
        let consumed = if review_open {
            // A6: the diff review (opened from an approval card's Review
            // diff) closes first — Escape must never interrupt the turn
            // that is waiting on that approval.
            self.perform_action(cx, "review.toggle", 0);
            true
        } else if screens::settings::snapshot().stop_pending {
            self.perform_action(cx, "server.stop.cancel", 0);
            true
        } else if screens::sidebar::menu_for().is_some()
            || screens::sidebar::renaming().is_some()
            || screens::sidebar::snapshot().chat_menu.is_some()
            || screens::sidebar::renaming_chat().is_some()
        {
            screens::sidebar::close_menu();
            self.perform_action(cx, "workspace.rename.cancel", 0);
            self.perform_action(cx, "session.rename.cancel", 0);
            true
        } else if screens::sidebar::sort_menu_open() {
            screens::sidebar::close_menu();
            true
        } else if settings_open {
            self.perform_action(cx, "settings.panel.close", 0);
            true
        } else if screens::sidebar::drawer_open() {
            self.perform_action(cx, "drawer.close", 0);
            true
        } else {
            false
        };
        if consumed {
            makepad_widgets::log!("[octoscode] chrome: Escape closed the top surface");
            self.sync_chrome(cx);
            self.view.redraw(cx);
        }
        consumed
    }

    /// A11 — once the link has been live (the shell is kept), the server it
    /// dials is the one IN USE: the Connect card a give-up returns to names
    /// it (A12's rule), whatever the card prefilled before it answered.
    fn pin_server_in_use(&mut self) {
        let b = self.bridge.lock().unwrap();
        let Some(conv) = b.conv.as_ref() else { return };
        let base = conv.endpoint();
        let mut ui = b.screens.lock().unwrap();
        if ui.server != base {
            ui.endpoint_error = screens::connect::endpoint_error(&base);
            ui.server = base;
        }
    }

    /// Card #28e — move the chrome state (FlowUi flags + store) onto the view:
    /// the first-run swap, the review panel / settings drawer / palette /
    /// dimmer visibility, and the GOALS/LOOPS/FLEET sidebar sections.
    /// A1 — mount the first-run Connect card ([`fluid::connect_card`]) into
    /// the screen dock, centered in the pane right of the sidebar.
    ///
    /// The mount key covers what the card DRAWS except the typed field texts:
    /// typing must never remount the inputs (the #32h lesson — a remount
    /// replaces the focused TextInput). The remembered token is pushed into
    /// the masked input after each mount; the live endpoint validation line
    /// is set in place.
    fn mount_connect_card(&mut self, cx: &mut Cx) {
        let m = conv_layout::current();
        let left = if m.density == conv_layout::Density::Phone
            || (self.window_w != 0.0 && self.window_w < conv_layout::breakpoint())
        {
            0.0
        } else {
            conv_layout::first_run_seat()
        };
        // A Connect still "in flight" after the transport gave up is a failed
        // attempt (the dial is asynchronous; only a URL error comes back from
        // `Conversation::connect` itself).
        {
            let b = self.bridge.lock().unwrap();
            let state = b.store.connection();
            let mut ui = b.screens.lock().unwrap();
            // The server closed the connection with auth_expired: say so once
            // (the transport stopped re-dialing; a probe would only repeat the
            // refused credential).
            if b.conv.as_ref().is_some_and(|c| c.take_auth_expired()) {
                ui.note_connect_error(
                    screens::a9_connect::AUTH_EXPIRED,
                    &screens::connect::clock_12h(),
                );
            }
            let gave_up = state == "Failed"
                || state
                    .strip_prefix("Reconnecting { attempt: ")
                    .and_then(|r| r.trim_end_matches(" }").parse::<u32>().ok())
                    .is_some_and(|n| n >= 2);
            if ui.connecting && ui.attempt_attached && gave_up {
                // A9: ask the server why (a refused token, a closed port, a
                // refused origin) before classifying (screens::a9_connect).
                let handle = self.runtime.as_ref().map(|r| r.handle().clone());
                screens::a9_connect::on_gave_up(&mut ui, handle.as_ref());
            }
        }
        let (view, token, endpoint_error) = {
            let b = self.bridge.lock().unwrap();
            let ui = b.screens.lock().unwrap();
            (ui.view(), ui.token.clone(), ui.endpoint_error)
        };
        // A11 — the discovery offer: the key follows the offer that APPEARED
        // (sticky), so a dismissal hides it in place below instead of
        // remounting the fields being typed into.
        let offer = screens::discovery::offer();
        // A desktop that already has its server (a shell's kernel, or a live
        // connection with no session yet) asks for a workspace, never a server.
        let (workspace_busy, workspace_failed, ask_workspace) = {
            let b = self.bridge.lock().unwrap();
            let state = b.store.connection();
            let ask = crate::desk::active() && (self.embedded_in_octosense || state == "Live");
            // A shell's port that closed stays closed until someone asks again.
            let failed = ask && self.embedded_in_octosense && state == "Failed";
            // The port stays short of `Live` until a session opens there: once
            // the kernel has said what it offers, this window waits for a
            // folder from the person, not for the kernel.
            let up = !b.store.domains.config.supported_methods().is_empty();
            (ask && state != "Live" && !failed && !up, failed, ask)
        };
        let no_provider = screens::board1::no_provider();
        // A sheet gets a quiet, non-interactive reminder of the underlying step.
        let sheet_up = (ask_workspace || crate::desk::active()) && screens::board1::is_open();
        self.first_run_default = if sheet_up || !ask_workspace || workspace_busy {
            None
        } else if workspace_failed {
            Some("host.retry".to_owned())
        } else if no_provider && crate::desk::hosted() {
            Some("host.providers".to_owned())
        } else {
            Some("b1.open.workspace".to_owned())
        };
        // Only what the card draws: a transport's retries change the connection
        // state many times a minute, and each remount would take the fields
        // being typed into.
        let key = (
            view.error.clone(),
            format!(
                "{ask_workspace}|{workspace_busy}|{workspace_failed}|{no_provider}|{sheet_up}|{}|{}|{}|{:?}|{}|{}|{}",
                view.error_actions,
                view.last_tried,
                view.connecting,
                m.density,
                screens::theme::resolved(),
                screens::discovery::appeared().unwrap_or_default(),
                // A24: a language switch re-lowers the card.
                i18n::language().code()
            ),
        );
        if self.connect_key.as_ref() != Some(&key) {
            let dsl = if sheet_up {
                fluid::first_run_backdrop(ask_workspace)
            } else if ask_workspace {
                fluid::open_workspace_state(left, workspace_busy, workspace_failed, no_provider, &view.error)
            } else {
                fluid::connect_card_with_offer(&view, &m, left, offer.as_ref())
            };
            let dsl = screens::theme::retint_dsl(&dsl);
            let splash = self.view.splash(cx, ids!(screen_splash));
            match self.mounts.mount(cx, &splash, &dsl) {
                Ok(_) => {
                    self.connect_key = Some(key);
                    self.connect_token_pending = true;
                    // The card's two controls and two fields, routed by id
                    // (the screen_taps / connect_inputs loops in
                    // handle_event) to the board-2 action table.
                    self.screen_taps = vec![
                        (live_id!(connect_btn), "connect".to_owned()),
                        (live_id!(connect_solo), "connect.use_local_solo".to_owned()),
                        (live_id!(open_ws_retry), "host.retry".to_owned()),
                        (live_id!(open_ws_providers), "host.providers".to_owned()),
                        (live_id!(open_ws_close), "host.close".to_owned()),
                        (live_id!(open_ws_cancel), "host.close".to_owned()),
                    ];
                    self.connect_inputs = vec![
                        (live_id!(connect_server), "input.server".to_owned()),
                        (live_id!(connect_token), "input.token".to_owned()),
                    ];
                    // A9: a refused token focuses the token field (its value
                    // is kept, ConnectionPanel.tsx:76-90).
                    self.a9_after_connect_mount(cx);
                }
                Err(e) => makepad_widgets::log!("[octoscode] connect mount: {e}"),
            }
        }
        if self.connect_token_pending {
            self.connect_token_pending = false;
            if !token.is_empty() {
                // Masked by the input itself (`is_password: true`); never
                // logged.
                self.view
                    .text_input(cx, &[live_id!(screen_splash), live_id!(connect_token)])
                    .set_text(cx, &token);
            }
            self.apply_token_visibility(cx);
        }
        // A9: a refused token's deferred focus (after the card was drawn).
        self.a9_connect_tick(cx);
        // The live validation line takes room only while it says something.
        self.view
            .label(cx, &[live_id!(screen_splash), live_id!(connect_server_error)])
            .set_text(cx, endpoint_error.map(i18n::tr).unwrap_or(""));
        self.view
            .widget(cx, &[live_id!(screen_splash), live_id!(connect_server_error)])
            .set_visible(cx, endpoint_error.is_some());
        // A Mac's default stays off until there is an address that can be tried.
        if crate::desk::active() {
            let ready = endpoint_error.is_none() && !view.server.trim().is_empty();
            for (id, shown) in [
                (live_id!(connect_btn_on), ready),
                (live_id!(connect_btn_label), ready),
                (live_id!(connect_btn_off), !ready),
                (live_id!(connect_btn_label_off), !ready),
            ] {
                self.view.widget(cx, &[live_id!(screen_splash), id]).set_visible(cx, shown);
            }
        }
        // A11: a used or dismissed offer leaves the card in place.
        self.view
            .widget(cx, &[live_id!(screen_splash), live_id!(connect_offer_box)])
            .set_visible(cx, offer.is_some());
    }

    /// A1 — follow the latest turn again (the web's `jumpToLatest` on send):
    /// the timeline enters tail mode, so the new prompt and its streamed
    /// answer stay in view even after the person scrolled up to read.
    fn follow_latest(&mut self, cx: &mut Cx) {
        if let Some(mut list) = self.view.portal_list(cx, ids!(timeline_list)).borrow_mut() {
            list.set_tail_range(true);
        }
        self.view.redraw(cx);
    }

    /// A1 — the composer row's label maxima ([`fluid::composer_row_fit`]) on
    /// the LIVE labels: the composer's DSL carries no width, so a resize
    /// never remounts it (each remount replaced the TextInput; measured on a
    /// maximize: nine remounts and the typed draft gone).
    /// A10 — the composer's two seats (web `SessionControlBar`): a missing
    /// capability removes its seat (no dead control); the menus open above
    /// the seats' measured rects (module-view coordinates).
    fn sync_seats(&mut self, cx: &mut Cx) {
        let store = { self.bridge.lock().unwrap().store.clone() };
        let (perm, model) = (
            screens::board3::seats::permission_seat(&store),
            screens::board3::seats::model_seat(&store),
        );
        let (perm_held, model_held) = screens::board3::seats::seats_held(&store);
        self.view
            .widget(cx, &[live_id!(composer_splash), live_id!(i0_composer_2)])
            .set_visible(cx, perm || perm_held);
        self.view
            .widget(cx, &[live_id!(composer_splash), live_id!(i0_composer_model)])
            .set_visible(cx, model || model_held);
        if crate::desk::active() {
            self.view
                .widget(cx, &[live_id!(composer_splash), live_id!(i0_composer_2_veil)])
                .set_visible(cx, perm_held);
            self.view
                .widget(cx, &[live_id!(composer_splash), live_id!(i0_composer_model_veil)])
                .set_visible(cx, model_held);
        }
        let origin = self.view.area().rect(cx).pos;
        let anchor = |r: Rect| {
            (r.size.x > 0.0).then(|| screens::board3::seats::Anchor {
                x: r.pos.x - origin.x,
                y: r.pos.y - origin.y,
                w: r.size.x,
                h: r.size.y,
            })
        };
        let p = anchor(self.view.widget(cx, &[live_id!(composer_splash), live_id!(i0_composer_2)]).area().rect(cx));
        let m = anchor(self.view.widget(cx, &[live_id!(composer_splash), live_id!(i0_composer_model)]).area().rect(cx));
        screens::board3::host::set_seat_anchors(p, m);
        // The web reads the permission profile when a Session opens: the seat
        // names the server's preset before its menu is ever opened.
        if perm && store.domains.profile.permission().is_none() {
            if let Some(session) = store.active_session() {
                if screens::board3::host::seat_read_needed(&session) {
                    self.board3_outcome(
                        cx,
                        screens::board3::host::Outcome::Spawn(screens::board3::host::Job::PermissionLoad),
                    );
                }
            }
        }
    }

    /// The composer seats' LIVE labels, set in place (validation 330786aa):
    /// the permission read-back and the selected model land just after
    /// connecting, and while they rode the composer's DSL each landing
    /// re-mounted it — the TextInput someone had clicked into was replaced
    /// and their first message vanished. Same values as the bindings
    /// (`composer.permission`, `composer.model`); the phone keeps the mode
    /// word alone (`fluid::compact_permission_label`).
    fn sync_composer_seats(&mut self, cx: &mut Cx, remounted: bool) {
        let (approval, mut model, unchosen_in) = {
            let b = self.bridge.lock().unwrap();
            let unchosen = !b.store.domains.profile.llm_models().iter().any(|m| m.selected);
            (
                screens::board3::seats::permission_seat_label(&b.store),
                screens::board3::seats::model_seat_label(&b.store),
                if unchosen { b.store.active_session() } else { None },
            )
        };
        // A server that lists no models still says which one is running, in
        // the words people read ("DeepSeek V4 Flash", not its id).
        if let (true, Some(session)) = (crate::desk::active(), unchosen_in) {
            if let Some(running) = screens::board3::strip::reported_model(&session, &screens::board3::host::state().strip) {
                model = crate::desk::model_word(&running);
            }
        }
        let approval = approval.unwrap_or_else(|| crate::i18n::tr("Ask for approval").to_owned());
        let approval = match conv_layout::current().density {
            conv_layout::Density::Phone => fluid::compact_permission_label(&approval).to_owned(),
            conv_layout::Density::Desktop => approval,
        };
        let want = (approval, model);
        if !remounted && self.composer_seats.as_ref() == Some(&want) {
            return;
        }
        self.view
            .widget(cx, &[live_id!(composer_splash), live_id!(i0_composer_2_0)])
            .set_text(cx, &want.0);
        self.view
            .widget(cx, &[live_id!(composer_splash), live_id!(i0_composer_4)])
            .set_text(cx, &want.1);
        self.composer_seats = Some(want);
        // A13: the room splits by what the two live labels need.
        self.apply_composer_fit(cx);
    }

    /// #19 — a New chat that kept the empty chat puts the person in its
    /// composer, the caret after anything already there.
    fn focus_composer(&mut self, cx: &mut Cx) {
        let input = self.view.text_input(cx, &[live_id!(composer_splash), live_id!(i0_composer_0)]);
        input.take_key_focus(cx);
        let index = input.text().len();
        input.set_cursor(cx, makepad_widgets::text::selection::Cursor { index, prefer_next_row: false }, false);
    }

    /// Give the focus and the caret back to a re-mounted composer once its
    /// new TextInput has been drawn (focusing an undrawn widget does not
    /// hold — the Connect card's token focus waits the same way).
    fn composer_refocus_tick(&mut self, cx: &mut Cx) {
        let Some((cursor, at)) = self.composer_refocus else { return };
        if at.elapsed() < std::time::Duration::from_millis(60) {
            SignalToUI::set_ui_signal();
            return;
        }
        self.composer_refocus = None;
        let input = self.view.text_input(cx, &[live_id!(composer_splash), live_id!(i0_composer_0)]);
        input.take_key_focus(cx);
        let index = cursor.index.min(input.text().len());
        input.set_cursor(cx, makepad_widgets::text::selection::Cursor { index, ..cursor }, false);
        makepad_widgets::log!("[octoscode] composer re-mount gave the focus back (caret {index})");
    }

    fn apply_composer_fit(&mut self, cx: &mut Cx) {
        let mut approval = self
            .view
            .widget(cx, &[live_id!(composer_splash), live_id!(i0_composer_2_0)]);
        let mut model = self
            .view
            .widget(cx, &[live_id!(composer_splash), live_id!(i0_composer_4)]);
        // Startup defers the composer until its column has been measured.
        // An empty widget has no script source to apply the layout to.
        if approval.is_empty() || model.is_empty() {
            return;
        }
        // A13: the room splits by what the two live labels need.
        let fit = fluid::composer_row_fit_for(&conv_layout::current(), &approval.text(), &model.text());
        let (approval_max, model_max) = (fit.approval_max, fit.model_max);
        script_apply_eval!(cx, approval, { max_width: #(approval_max) });
        script_apply_eval!(cx, model, { max_width: #(model_max) });
    }

    /// A1 — the token field's eye: masked (eye shown) by default; revealed
    /// (eye-off shown) only while the person asked to see it.
    fn apply_token_visibility(&mut self, cx: &mut Cx) {
        let visible = self.token_visible;
        self.view
            .text_input(cx, &[live_id!(screen_splash), live_id!(connect_token)])
            .set_is_password(cx, !visible);
        self.view
            .widget(cx, &[live_id!(screen_splash), live_id!(connect_eye_show)])
            .set_visible(cx, !visible);
        self.view
            .widget(cx, &[live_id!(screen_splash), live_id!(connect_eye_hide)])
            .set_visible(cx, visible);
    }

    /// A1 — track the conversation geometry ([`conv_layout::Metrics`]) from
    /// the MEASURED layout of the previous frame: the module's own width
    /// (the shell's WM resizes it without any window event) and the
    /// conversation pane's (the sidebar, the review panel and the settings
    /// drawer all narrow it). On a change the lowering cache drops (rows
    /// embed the column-dependent caps) and the composer dock re-centres;
    /// the timeline rows read the same metrics per draw.
    fn track_conversation_geometry(&mut self, cx: &mut Cx, shell: DVec2) {
        // The module's own rect: under `OCTOSENSE_WINDOW_SIZE` A3's
        // `env_frame` draws it in that WxH frame, so this is the phone width.
        let module = self.view.area().rect(cx);
        let win_w = module.size.x;
        // An embedded desktop shell's dock floats over the bottom ~90 px of its window
        // (#28e2: dock top y≈810 at 900 tall). A floating module window ends
        // above it; a MAXIMIZED one reaches into it and the dock covered the
        // composer (measured: module bottom 888 of 900). Inset the composer
        // by exactly the overlap. Standalone windows and the phone shell
        // have no such dock, so they only need the normal composer padding.
        const DOCK_ZONE: f64 = 92.0;
        let dock_overlap = if self.embedded_in_octosense
            && shell.x > conv_layout::PHONE_BREAKPOINT
            && shell.y > 0.0
            && module.size.y > 0.0
        {
            (DOCK_ZONE - (shell.y - (module.pos.y + module.size.y))).clamp(0.0, DOCK_ZONE)
        } else {
            0.0
        };
        let dock_overlap = dock_overlap.round();
        let dock_changed = (dock_overlap - self.dock_overlap).abs() > 0.5;
        self.dock_overlap = dock_overlap;
        let pane_w = self
            .view
            .widget(cx, ids!(conversation_column))
            .area()
            .rect(cx)
            .size
            .x;
        if win_w <= 0.0 {
            return;
        }
        // The responsive breakpoints (sidebar < 760) follow the module's
        // REAL width: a WM resize of the module window fires no window event
        // (WindowGeomChange reports the shell's native window).
        if std::env::var_os("OCTOSENSE_WINDOW_SIZE").is_none() && (win_w - self.window_w).abs() > 0.5 {
            // A menu anchored to the old field must not be left over the
            // wrong controls when the shell resizes an embedded window.
            if crate::desk::active() && screens::board3::host::open_dialog() == Some(screens::board3::host::Dialog::Launch)
                && screens::launch::is_no_profile(&screens::launch::snapshot()) && screens::onboarding::menu_open()
            {
                screens::onboarding::perform("b3.onb.menu.close", 0);
            }
            self.window_w = win_w;
            SignalToUI::set_ui_signal();
        }
        // On the first-run screen the conversation pane is hidden (no rect):
        // estimate it from the module so the Connect card still gets the
        // right density and sidebar offset (measured: on the 412 px phone it
        // kept the desktop's 261 px offset and squeezed to 119 px).
        let pane_w = if pane_w > 0.0 {
            pane_w
        } else if win_w >= conv_layout::breakpoint() {
            // A12: the shell (live or a retained outage) seats the sidebar.
            let live = self.bridge.lock().unwrap().store.keeps_shell();
            let seat = if live { conv_layout::sidebar_seat() } else { conv_layout::first_run_seat() };
            (win_w - seat).max(1.0)
        } else {
            win_w
        };
        let changed = conv_layout::set_geometry(win_w, pane_w);
        if changed {
            // The composer mounts only against a measured geometry
            // (`sync_labels`, event side): wake it once this lands.
            SignalToUI::set_ui_signal();
        }
        let m = conv_layout::current();
        if !changed && !dock_changed && self.applied_metrics == Some(m) {
            return;
        }
        self.applied_metrics = Some(m);
        self.apply_composer_fit(cx);
        if let Some(mut dock) = self.view.view(cx, ids!(composer_dock)).borrow_mut() {
            let side = m.composer_side_pad();
            dock.layout.padding.left = side;
            dock.layout.padding.right = side;
            let (top, bottom) = match m.density {
                conv_layout::Density::Desktop => crate::desk::by((10.0, 16.0), (8.0, 12.0)),
                conv_layout::Density::Phone => (8.0, 10.0),
            };
            dock.layout.padding.top = top;
            dock.layout.padding.bottom = bottom + dock_overlap;
        }
        // Lowered rows embed the column width (bubble/prose caps): drop the
        // lowering cache so every visible row re-lowers once.
        self.cache = ScreenCache::default();
        self.view.redraw(cx);
    }

    fn sync_chrome(&mut self, cx: &mut Cx) {
        // Card #28e — the headless-capture gate: `OCTOSCODE_CHROME=review|
        // settings|palette|fleet` pre-opens that surface deterministically (a
        // headless run cannot click the toggle). Parsed once per process.
        // #M2: `fleet` is the 4th arm (see chrome_env).
        let (env_review, env_settings, env_palette, _env_fleet) = chrome_env();
        // A12 — `live` here means "the shell is up": the connection is live,
        // or it WAS live and is re-dialing (the outage keeps the sidebar and
        // the conversation, `Store::keeps_shell`). Only a first connect, a
        // give-up with nothing retained, or a voluntary leave shows the
        // first-run Connect card.
        let (live, review, settings, palette) = {
            let b = self.bridge.lock().unwrap();
            (
                b.store.keeps_shell(),
                b.ui.lock().map(|u| u.review_open()).unwrap_or(false) || env_review,
                b.ui.lock().map(|u| u.settings_open()).unwrap_or(false) || env_settings,
                b.ui.lock().map(|u| u.palette_open()).unwrap_or(false) || env_palette,
            )
        };
        // First run (board 4 frame 4): before a connection the window shows
        // only the centered card area; the base chrome is hidden.
        // #28e3 item 1: the authoritative window width. Hidden-window
        // captures never fire WindowGeomChange, and the shell sizes the
        // window FROM this env — so when present it IS the width; real
        // windows (no env) keep the event-tracked value instead.
        if let Some((w, h)) = env_frame() {
            self.window_w = w;
            self.window_h = h;
        }
        // #32h A: a phone that never resized (the app opens full-screen; no
        // WindowGeomChange arrives) kept window_w at 0.0 and got the DESKTOP
        // shell — the sidebar stayed at 384 px and the composer sat off the
        // right edge (device /snap: i0_composer_0 [295,512,89,48]). Seed the
        // width from the root view's LAID-OUT rect when no event/env ever
        // set it: the instrument numbers are the truth on every target.
        if self.window_w == 0.0 {
            let w = self.view.area().rect(cx).size.x;
            if w > 0.0 {
                self.window_w = w;
            }
        }
        // #28e3 item 1: the responsive layout. The center column keeps a
        // 420 px minimum: at wide windows (>= 1260 = 260 sidebar + 2x10
        // spacing + 420 center + 560 review) the docked panels reserve their
        // room via the columns spacers and the overlay docks paint exactly
        // over them; below that the spacers hide and the docks OVERLAY from
        // the right with the dimmer. Below 760 px the sidebar hides too
        // (Codex-style). A panel's dock wrapper hides with it (a visible
        // Fill/Fill overlay would shadow the composer's buttons).
        let wide = self.window_w == 0.0 || self.window_w >= 1260.0;
        // A1: at phone width the first-run sidebar hides like the live one;
        // the Connect card then takes the whole screen.
        let width_hides_sidebar = self.window_w != 0.0 && self.window_w < conv_layout::breakpoint();
        // A Mac's window has no sidebar until it has something to list.
        let first_run_side = !width_hides_sidebar && !crate::desk::active();
        self.view
            .widget(cx, ids!(first_run_sidebar))
            .set_visible(cx, first_run_side);
        self.view
            .widget(cx, ids!(first_run_rule))
            .set_visible(cx, first_run_side);
        self.view.widget(cx, ids!(base)).set_visible(cx, live);
        self.view.widget(cx, ids!(first_run)).set_visible(cx, !live);
        // A3 (board 2): the sidebar's seat — the desktop column over its
        // spacer, or the compact drawer (min(320, w-48)) over the scrim; the
        // header's menu trigger opens the drawer (the web's compact
        // `navigationTrigger`, App.tsx:2359-2369). `OCTOSCODE_DRAWER_OPEN`
        // is the capture seed for the open drawer.
        if self.sidebar_open {
            self.sidebar_open = false;
            screens::sidebar::set_drawer_open(true);
        }
        if self.window_h == 0.0 || (crate::desk::active() && env_frame().is_none()) {
            let h = self.view.area().rect(cx).size.y;
            if h > 0.0 || self.window_h == 0.0 {
                self.window_h = h;
            }
        }
        {
            let (store, history_unsettled, no_rows) = {
                let b = self.bridge.lock().unwrap();
                let history = match (b.store.active_session(), b.conv.as_ref()) {
                    (Some(s), Some(conv)) => Some(conv.history(&s)),
                    _ => None,
                };
                let open_phase = match (b.store.active_session(), b.conv.as_ref()) {
                    (Some(s), Some(conv)) => conv.open_phase(&s),
                    _ => None,
                };
                crate::desk::note_chat_open(open_phase);
                let no_rows = crate::desk::active() && screen::timeline_rows(&b.store, false).is_empty();
                // A chat with rows on screen isn't loading or failed to a
                // person, whatever its older history did.
                crate::desk::note_history_loading(no_rows && matches!(history, Some(flow::History::Loading)));
                crate::desk::note_history_failed(no_rows && matches!(history, Some(flow::History::Failed(_))));
                let unsettled = history.is_some_and(|h| h != flow::History::Ready);
                (b.store.clone(), unsettled, no_rows)
            };
            let (w, h) = (self.window_w, self.window_h);
            let mut chrome = std::mem::take(&mut self.chrome);
            chrome.origin = {
                let r = self.view.area().rect(cx);
                (r.pos.x, r.pos.y)
            };
            chrome.history_unsettled = history_unsettled;
            chrome.no_rows = no_rows;
            chrome.sync(cx, &self.view, &store, live, settings, w, h);
            self.chrome = chrome;
        }
        self.view.widget(cx, ids!(review_dock)).set_visible(cx, review);
        self.view.widget(cx, ids!(review_panel)).set_visible(cx, review);
        self.view
            .widget(cx, ids!(columns_review_spacer))
            .set_visible(cx, wide && review);
        // A3: Settings is the centred dialog (desktop) / full sheet (compact)
        // over the dimmer — no docked column, so its spacer stays hidden.
        // On a desktop a sheet opened from it takes its place, and closing that
        // sheet brings it back: one sheet at a time, as on a Mac.
        // Settings' own Model menu opens over it, and Settings stays.
        let settings_shown = settings && (!settings_covered() || screens::board3::host::settings_menu_up());
        self.view.widget(cx, ids!(settings_dock)).set_visible(cx, settings_shown && live);
        self.view.widget(cx, ids!(settings_drawer)).set_visible(cx, settings_shown && live);
        self.view
            .widget(cx, ids!(columns_settings_spacer))
            .set_visible(cx, false);
        self.view.widget(cx, ids!(palette)).set_visible(cx, palette);
        self.view.widget(cx, ids!(palette_dock)).set_visible(cx, palette);
        let mut driven = false;
        if crate::desk::active() && palette {
            // The composer is typing the command: one "/" on screen, there.
            driven = {
                let b = self.bridge.lock().unwrap();
                let slash = b.ui.lock().map(|u| u.draft().starts_with('/')).unwrap_or(false);
                slash
            };
            self.view.widget(cx, ids!(palette_search_box)).set_visible(cx, !driven);
        }
        let near_composer = crate::desk::unified() && driven;
        let composer = self.view.widget(cx, &[live_id!(composer_splash), live_id!(i0_composer_0)]).area().rect(cx);
        // Completion fits the composer so a narrow window needn't cover the
        // sidebar. The separate palette keeps its 560-point maximum.
        let pw = if near_composer && composer.size.x > 0.0 {
            composer.size.x.min(560.0)
        } else if self.window_w > 0.0 {
            (self.window_w - 24.0).min(560.0)
        } else {
            560.0
        };
        if palette && (pw - self.palette_w).abs() > 0.5 {
            self.palette_w = pw;
            let mut p = self.view.widget(cx, ids!(palette));
            script_apply_eval!(cx, p, { width: #(pw) });
        }
        if palette {
            self.view.widget(cx, ids!(palette_hint)).set_visible(cx, !near_composer);
            self.view.widget(cx, ids!(palette_rule)).set_visible(cx, !near_composer);
            let root = self.view.area().rect(cx);
            let placement = if near_composer && root.size.x > 0.0 && composer.size.y > 0.0 {
                let room = (root.size.x - pw).max(0.0);
                let left = (composer.pos.x - root.pos.x).clamp(0.0, room);
                let x = if room > 0.0 { (left / room * 1000.0).round() / 1000.0 } else { 0.5 };
                let bottom = (root.pos.y + root.size.y - composer.pos.y + 6.0).max(0.0).round();
                (x, 1.0, 0.0, bottom)
            } else {
                (0.5, 0.0, if crate::desk::active() { 60.0 } else { 120.0 }, 0.0)
            };
            if self.palette_placement != Some(placement) {
                self.palette_placement = Some(placement);
                let (x, y, top, bottom) = placement;
                let mut dock = self.view.widget(cx, ids!(palette_dock));
                script_apply_eval!(cx, dock, { use mod.prelude.widgets.* align: Align{x: #(x) y: #(y)} });
                let mut card = self.view.widget(cx, ids!(palette));
                script_apply_eval!(cx, card, { use mod.prelude.widgets.* margin: Inset{top: #(top) bottom: #(bottom)} });
            }
        }
        if palette {
            self.fit_palette_list(cx);
        }
        self.view
            .widget(cx, ids!(dimmer))
            .set_visible(cx, (palette && !near_composer) || settings_shown || (review && !wide));
        // #28e4: the #29d proof-screen dock is visible only when
        // OCTOSCODE_SCREEN names one of them — a visible Fill/Fill wrapper
        // shadows the clicks under it. `connect` is NOT docked: it mounts in
        // the first-run card area (sync_labels).
        // #28e6: on first run the dock IS the Connect card area (the swap
        // probe proved the first-run-shaped slots mis-seat the card). A
        // visible Fill/Fill wrapper shadows clicks under it, but on first run
        // only the first-run chrome is under it.
        // #D2a root cause, fixed ONCE (A3): the dock's visibility used its own
        // whitelist (palette|error|loading, later +goal|loops|monitors) while
        // the mount arm above accepted ANY non-connect name — every other
        // mounted card was lowered, wired and drawn into a HIDDEN dock (0x0
        // rects, no screen_splash in /d). Both now read `docked_screen()`.
        // A19 — the launch panel on a connection with no Session yet (a fresh
        // server's onboarding) owns the first-run frame: no Connect form
        // behind it (the web shows its panel in the shell, App.tsx:2470-2490).
        let launch_holds = {
            let store = self.bridge.lock().unwrap().store.clone();
            screens::launch::holds_first_run(&store)
        };
        let screen_dock_shown = self.docked_screen().is_some() || (!live && !launch_holds);
        self.view
            .widget(cx, ids!(screen_dock))
            .set_visible(cx, screen_dock_shown);
        // The in-app dock carries its own close (the env dev mount does not).
        self.view
            .widget(cx, ids!(screen_dock_close_slot))
            .set_visible(cx, live && self.chrome.docked.is_some());

        // #A2: board 1's dock (visibility + mount at the module's size).
        self.sync_board1(cx);
    }

}

/// Card #28e — the `OCTOSCODE_CHROME` capture gate, parsed once.
/// `OCTOSCODE_CHROME=review|settings|palette|fleet` pre-opens a surface
/// deterministically (a headless run cannot click the toggle).
///
/// #M2: `fleet` added — the fleet card (`autonomy-06`) had **no** opener at
/// all, which is why `screens::fleet::lower` had 0 call sites. Returns a 4-tuple;
/// BOTH call sites are migrated in the same commit as this change
/// (`lib.rs:2293` review, `lib.rs:2574` the chrome table) — the #P4f2 lesson
/// about a signature change riding alone.
/// A3: `OCTOSENSE_WINDOW_SIZE=WxH` — the phone-size check. The desktop shell
/// does not size its windows from it, so the module draws INSIDE a WxH frame
/// (draw_walk) and lays out for that width: a real 360-wide layout, not a
/// desktop window whose content merely believes it is narrow.
fn env_frame() -> Option<(f64, f64)> {
    static FRAME: std::sync::OnceLock<Option<(f64, f64)>> = std::sync::OnceLock::new();
    *FRAME.get_or_init(|| {
        let sz = std::env::var("OCTOSENSE_WINDOW_SIZE").ok()?;
        let (w, h) = sz.split_once('x')?;
        let (w, h) = (w.trim().parse::<f64>().ok()?, h.trim().parse::<f64>().ok()?);
        (w > 0.0 && h > 0.0).then_some((w, h))
    })
}

fn chrome_env() -> (bool, bool, bool, bool) {
    static CHROME: std::sync::OnceLock<(bool, bool, bool, bool)> = std::sync::OnceLock::new();
    *CHROME.get_or_init(|| {
        let v = std::env::var("OCTOSCODE_CHROME")
            .unwrap_or_default()
            .to_lowercase();
        (v == "review", v == "settings", v == "palette", v == "fleet")
    })
}

// A9: the Widget impl lives in a9_host.rs (the fatal boundary wraps these
// two in catch_unwind); they are inherent methods here.
impl OctoscodeView {
    fn draw_walk_unguarded(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        // A3: the phone-size frame (`env_frame`) — the module draws in a
        // WxH box at the window's top-left, clipped to what the shell gives.
        let walk = match env_frame() {
            Some((w, h)) => Walk {
                width: Size::Fixed(w),
                height: Size::Fixed(h),
                ..walk
            },
            None => walk,
        };
        // The two lists share makepad's default item template, so a draw step's
        // widget uid is how it says WHICH list it is (captured once).
        if self.thread_uid == 0 {
            self.thread_uid = self.view.portal_list(cx, ids!(thread_list)).widget_uid().0;
            self.timeline_uid = self.view.portal_list(cx, ids!(timeline_list)).widget_uid().0;
            self.palette_uid = self.view.portal_list(cx, ids!(palette_list)).widget_uid().0;
            self.review_files_uid = self.view.portal_list(cx, ids!(review_files)).widget_uid().0;
            self.review_diff_uid = self.view.portal_list(cx, ids!(review_diff)).widget_uid().0;
        }
        let (thread_uid, timeline_uid, palette_uid, review_files_uid, review_diff_uid) = (
            self.thread_uid,
            self.timeline_uid,
            self.palette_uid,
            self.review_files_uid,
            self.review_diff_uid,
        );
        // A1: the conversation geometry from the measured layout (BEFORE the
        // lowering cache is taken: a width change drops it).
        let shell = cx.owning_window_or_root_pass_size();
        self.track_conversation_geometry(cx, shell);
        let metrics = conv_layout::current();
        // A1: the empty conversation — the mark, the question and the hint,
        // centered over the empty transcript (Timeline.tsx:111-134).
        {
            let (empty, workspace, history, refused) = {
                let b = self.bridge.lock().unwrap();
                let rows_empty = screen::timeline_rows(&b.store, false).is_empty();
                // A19b — a Session whose history is still loading, or could
                // not be read, never shows the empty welcome over it.
                let history = match (b.store.active_session(), b.conv.as_ref()) {
                    (Some(s), Some(conv)) => conv.history(&s),
                    _ => flow::History::Ready,
                };
                // A Mac's refused new chat says so where it would start.
                let refused = match (b.store.active_session(), b.conv.as_ref()) {
                    (Some(s), Some(conv)) if crate::desk::active() => conv.start_refused(&s),
                    _ => None,
                };
                let ws = b.store.active_session().and_then(|s| {
                    b.store
                        .domains
                        .session
                        .workspace_root(&s)
                        .and_then(|root| {
                            if crate::desk::active() {
                                if let Some(name) = screens::sidebar::renamed(&root) {
                                    return Some(name);
                                }
                            }
                            std::path::Path::new(root.trim_end_matches('/'))
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                        })
                });
                (rows_empty, ws, history, refused)
            };
            self.view.widget(cx, ids!(empty_state)).set_visible(cx, empty);
            if empty {
                let dsl = screens::theme::retint_dsl(&match (&history, &refused) {
                    (flow::History::Ready, Some(reason)) => fluid::start_state(reason),
                    (flow::History::Loading, _) => fluid::history_state(None, &metrics),
                    (flow::History::Failed(reason), _) => fluid::history_state(Some(reason), &metrics),
                    (flow::History::Ready, None) => fluid::empty_state(workspace.as_deref(), &metrics),
                });
                let splash = self.view.splash(cx, ids!(empty_splash));
                if let Err(e) = self.mounts.mount(cx, &splash, &dsl) {
                    makepad_widgets::log!("[octoscode] empty-state mount: {e}");
                }
            }
        }
        let row_side = metrics.column_side_pad();
        let folded = { self.bridge.lock().unwrap().ui.lock().unwrap().folded_turns() };
        // Both the lowering cache and the mount cache are taken OUT of self so the
        // loop body borrows only `bridge` (a local Arc) — `self.view.draw_walk`
        // already holds `self.view`.
        let mut cache = std::mem::take(&mut self.cache);
        let mut mounts = std::mem::take(&mut self.mounts);
        let bridge = self.bridge.clone();
        let mut tail_seen = self.tail_seen;
        let hold = self.tail_hold.is_some();
        let menu_folds = crate::desk::unified();

        while let Some(step) = self.view.draw_walk(cx, scope, walk).step() {
            if let Some(mut list) = step.as_portal_list().borrow_mut() {
                let uid = list.widget_uid().0;
                if uid == thread_uid {
                    // A3 (board 2 screens 1-5): the LEFT column is the native
                    // sidebar tree — workspace groups, session rows with their
                    // status and relative time, search hits — projected from
                    // the store by `screens::sidebar::project` (chrome.rs).
                    let store = { bridge.lock().unwrap().store.clone() };
                    chrome::draw_sidebar_list(cx, &mut list, &store, None);
                } else if uid == timeline_uid {
                    // A29 — the aside's tail hold: the shorter viewport's
                    // scroll-bar reset (makepad portal_list.rs:2327) must not
                    // drop a following transcript's newest rows under the
                    // panel.
                    tail_seen = [tail_seen[1], list.is_at_end()];
                    if hold {
                        list.set_tail_range(true);
                    }
                    // The CENTER column: one component per timeline entry, in
                    // display order (`screen::timeline_rows`).
                    let (live, rows) = {
                        let b = bridge.lock().unwrap();
                        let ctx = bindings::Ctx::new(&b.store, &b.ui);
                        let live = bindings::query(&ctx, "turn.active")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        // A4 + A1: the board-3 transcript rows (thinking, files,
                        // notices) composed over A1's folded base rows.
                        let rows = screens::board3::rows::timeline_folded_with_menu(&b.store, live, &folded, menu_folds);
                        (live, rows)
                    };
                    let _ = live;
                    list.set_item_range(cx, 0, rows.len());
                    // A29 — held: lay out from the newest row (the tail
                    // adjustment needs the last row drawn, which a shorter
                    // viewport no longer reaches) and fill upward, as a
                    // submit does.
                    if hold && !rows.is_empty() {
                        list.set_first_id_and_scroll(rows.len() - 1, 0.0);
                    }
                    while let Some(id) = list.next_visible_item(cx) {
                        let Some(trow) = rows.get(id) else { continue };
                        let item = list.item(cx, id, id!(TimelineItemTpl));
                        // A1: center the row in the web's column (the list
                        // spans the pane; its scrollbar stays at the edge).
                        let prev = id.checked_sub(1).and_then(|p| rows.get(p)).map(|r| r.layout_kind());
                        if let Some(mut v) = item.as_view().borrow_mut() {
                            v.layout.padding.left = row_side;
                            v.layout.padding.right = row_side;
                            v.layout.padding.top = screen::lead_gap(prev, trow.layout_kind());
                        }
                        // Card #21c item 2: no native kind label on screen; the
                        // kind is carried by the component's own node ids in `/g`.
                        let (body, what) = match trow {
                            screens::board3::rows::TRow::Base(row) => (
                                cache
                                    .lower(&bridge, row.kind, row.index, row.turn.as_deref())
                                    .unwrap_or_default(),
                                row.kind.id(),
                            ),
                            other => {
                                let store = { bridge.lock().unwrap().store.clone() };
                                // A6: mounted without the NAV hook (routed by the item taps below).
                                (screens::surfaces::host::quiet(&screens::board3::rows::lower(other, &store)), "board3-row")
                            }
                        };
                        let splash = item.splash(cx, ids!(item_splash));
                        if let Err(e) = mounts.mount(cx, &splash, &body) {
                            makepad_widgets::log!("[octoscode] {what} mount: {e}");
                        }
                        item.draw_all_unscoped(cx);
                    }
                } else if uid == palette_uid {
                    // Card #28e — the command palette's rows: (monospace) name
                    // + grey description, first row highlighted by the shell's
                    // hover state.
                    // A5 — the rows are the LIVE suggestions: the commands the
                    // server advertises, filtered by the slash draft / search
                    // text over names and aliases (`registry.ts`
                    // `commandSuggestions`), each running a native effect.
                    let (rows, sel) = {
                        let b = bridge.lock().unwrap();
                        let rows = crate::screens::palette::suggestions(
                            &b.store,
                            &crate::screens::palette::query_text(),
                        );
                        let sel = crate::screens::palette::selected_suggestion(&b.store);
                        (rows, sel)
                    };
                    // Keep the highlighted option in the 6-row viewport.
                    if let Some(pos) = sel.and_then(|s| rows.iter().position(|&r| r == s)) {
                        let first = list.first_id();
                        if pos < first {
                            list.set_first_id_and_scroll(pos, 0.0);
                        } else if pos >= first + 6 {
                            list.set_first_id_and_scroll(pos + 1 - 6, 0.0);
                        }
                    }
                    list.set_item_range(cx, 0, rows.len());
                    while let Some(id) = list.next_visible_item(cx) {
                        let Some(&row) = rows.get(id) else { continue };
                        let cmd = &crate::screens::palette::COMMANDS[row];
                        let item = list.item(cx, id, id!(PaletteRowTpl));
                        // #28e2 item 5 -> #31e: the highlight follows the
                        // LIVE selection (↑/↓ move it; CommandPalette.tsx:66's
                        // roving selection), no longer hardcoded row 0.
                        item.widget(cx, ids!(palette_row_bg)).set_visible(cx, Some(row) == sel);
                        // A24: the description in the current language (the name is an identifier).
                        let description = crate::desk::command(cmd.description, i18n::tr(cmd.description));
                        // n11o (E9 2): a Mac leads with what the command does and keeps
                        // its slash name muted at the trailing edge, as a menu its key.
                        let (lead, trail): (&str, &str) =
                            if crate::desk::active() { (description.as_ref(), cmd.name) } else { (cmd.name, description.as_ref()) };
                        item.label(cx, ids!(palette_row_name)).set_text(cx, lead);
                        item.label(cx, ids!(palette_row_desc)).set_text(cx, trail);
                        item.draw_all_unscoped(cx);
                    }
                } else if uid == review_files_uid {
                    // #36c: the review sheet's file rows, from the screen cache
                    // through `bindings::query` (bindings.rs:172-173 routes
                    // `review::query`, so `review.file{N}.path/add/del` resolve
                    // live — the same read path as `turn.active` above).
                    //
                    // The card's own bindings expose THREE file slots
                    // (`review.file1..3.*`), so the visible window is the
                    // intersection of what the cache holds and what is bound.
                    let (paths, adds, dels) = {
                        let b = bridge.lock().unwrap();
                        let ctx = bindings::Ctx::new(&b.store, &b.ui);
                        let s = |id: &str| {
                            bindings::query(&ctx, id)
                                .and_then(|v| v.as_str().map(str::to_owned))
                                .unwrap_or_default()
                        };
                        let files: Vec<(String, String, String)> = (1..=3)
                            .map(|n| {
                                (
                                    s(&format!("review.file{n}.path")),
                                    s(&format!("review.file{n}.add")),
                                    s(&format!("review.file{n}.del")),
                                )
                            })
                            .take_while(|(p, _, _)| !p.is_empty())
                            .collect();
                        (
                            files.iter().map(|f| f.0.clone()).collect::<Vec<_>>(),
                            files.iter().map(|f| f.1.clone()).collect::<Vec<_>>(),
                            files.iter().map(|f| f.2.clone()).collect::<Vec<_>>(),
                        )
                    };
                    list.set_item_range(cx, 0, paths.len());
                    while let Some(id) = list.next_visible_item(cx) {
                        let (Some(path), Some(add), Some(del)) =
                            (paths.get(id), adds.get(id), dels.get(id))
                        else {
                            continue;
                        };
                        let item = list.item(cx, id, id!(ReviewFileRowTpl));
                        item.label(cx, ids!(review_file_status))
                            .set_text(cx, if id == 0 { "M" } else { " " });
                        item.label(cx, ids!(review_file_path)).set_text(cx, path);
                        item.label(cx, ids!(review_file_add)).set_text(cx, add);
                        item.label(cx, ids!(review_file_del)).set_text(cx, del);
                        item.draw_all_unscoped(cx);
                    }
                } else if uid == review_diff_uid {
                    // #36c: the SELECTED file's diff — the eight
                    // `review.line0..7` / `review.num0..7` card slots. The
                    // window is the slots that actually resolve, so a short
                    // preview shows short rather than blank filler rows.
                    // #36e item 2: the third field is the line's KIND, read from
                    // the cache rather than a binding — `review.markN` exists
                    // only for N=2..6 and there is no `review.kindN`, so a
                    // binding-driven tint would tint the wrong rows.
                    // `Line::mark` (`review.rs:145`) already collapses the wire
                    // kinds to added/removed/context, the same collapse as the
                    // web's `diffKind` (`diff-presentation.ts:17-23`).
                    let lines: Vec<(String, String, &'static str)> = {
                        let b = bridge.lock().unwrap();
                        let ctx = bindings::Ctx::new(&b.store, &b.ui);
                        let s = |id: &str| {
                            bindings::query(&ctx, id)
                                .and_then(|v| v.as_str().map(str::to_owned))
                                .unwrap_or_default()
                        };
                        let marks: Vec<&'static str> = {
                            let st = crate::screens::review::ui();
                            (0..8)
                                .map(|i| {
                                    st.lines
                                        .get(i)
                                        .map(crate::screens::review::Line::mark)
                                        .unwrap_or("")
                                })
                                .collect()
                        };
                        (0..8)
                            .map(|i| {
                                (
                                    s(&format!("review.line{i}")),
                                    s(&format!("review.num{i}")),
                                    marks[i],
                                )
                            })
                            .collect()
                    };
                    let shown = lines
                        .iter()
                        .rposition(|(text, _, _)| !text.is_empty())
                        .map(|last| last + 1)
                        .unwrap_or(0);
                    list.set_item_range(cx, 0, shown);
                    while let Some(id) = list.next_visible_item(cx) {
                        let Some((text, num, mark)) = lines.get(id) else {
                            continue;
                        };
                        let item = list.item(cx, id, id!(ReviewLineRowTpl));
                        item.label(cx, ids!(review_line_num)).set_text(cx, num);
                        item.label(cx, ids!(review_line_text)).set_text(cx, text);
                        // The web's +/− tint (DiffReviewDialog.module.css:45-54):
                        // added green, removed red, context none. The four
                        // layers are HARD-CODED literals (two per palette) and
                        // this feed shows the one matching the resolved palette
                        // and the line's mark. Two measured facts forced this
                        // shape: the linked rev has no `set_bg_color`, so a
                        // colour cannot be set after mounting; and a `#(...)`
                        // spliced `draw_bg.color` delivers NOTHING (an A/B in
                        // one run: hardcoded `#00ff00` painted, the spliced
                        // layer beside it stayed the panel colour), so the hex
                        // has to be authored in the script.
                        let dark = crate::screens::theme::resolved() == "dark";
                        let (add_id, del_id) = if dark {
                            (
                                live_id!(review_line_bg_add_dark),
                                live_id!(review_line_bg_del_dark),
                            )
                        } else {
                            (
                                live_id!(review_line_bg_add_light),
                                live_id!(review_line_bg_del_light),
                            )
                        };
                        item.widget(cx, &[add_id]).set_visible(cx, *mark == "+");
                        item.widget(cx, &[del_id]).set_visible(cx, *mark == "-");
                        item.draw_all_unscoped(cx);
                    }
                }
            }
        }
        self.cache = cache;
        self.mounts = mounts;
        self.tail_seen = tail_seen;
        // A6: a row the person just opened is revealed (its grown body in
        // view, its header kept) — the list never re-measures it otherwise.
        self.surfaces_after_draw(cx);
        // A1: the areas now hold THIS frame's layout. A resize (the WM
        // maximizing the module, a panel opening) is only visible here, so
        // re-check: a change drops the cache and redraws once more with the
        // right column (before this, the first post-resize frame kept the
        // old column until some unrelated event).
        let shell = cx.owning_window_or_root_pass_size();
        self.track_conversation_geometry(cx, shell);
        // A8 — a remounted board-3 dialog gets its body scroll back once this
        // frame laid it out (a scroll set before the layout clamps to 0).
        if let Some(y) = screens::board3::host::take_pending_scroll() {
            self.view
                .view(cx, &[live_id!(board3_splash), live_id!(b3_scroll)])
                .set_scroll_pos(cx, dvec2(0.0, y));
            self.view.redraw(cx);
        } else if let Some(row) = screens::board3::host::take_pending_reveal() {
            // A Mac list's selection, moved by the keyboard, stays in view.
            let scroll = self.view.view(cx, &[live_id!(board3_splash), live_id!(b3_scroll)]);
            let r = self.view.widget(cx, &[live_id!(board3_splash), LiveId::from_str(&row)]).area().rect(cx);
            let s = scroll.area().rect(cx);
            if r.size.y > 0.0 && s.size.y > 0.0 {
                let dy = if r.pos.y < s.pos.y {
                    r.pos.y - s.pos.y
                } else if r.pos.y + r.size.y > s.pos.y + s.size.y {
                    (r.pos.y + r.size.y) - (s.pos.y + s.size.y)
                } else {
                    0.0
                };
                if let Some(at) = host_makepad::scroll_y(&scroll).filter(|_| dy != 0.0) {
                    let y = (at + dy).max(0.0);
                    scroll.set_scroll_pos(cx, dvec2(0.0, y));
                    self.view.redraw(cx);
                }
            }
        }
        if let Some(y) = screens::onboarding::take_menu_scroll() {
            let scroll = self.view.view(cx, &[live_id!(board3_splash), live_id!(b3_onb_list_scroll)]);
            if scroll.area().rect(cx).size.y > 0.0 {
                scroll.set_scroll_pos(cx, dvec2(0.0, y));
                self.view.redraw(cx);
            }
        }
        // A field needs this frame's layout before it can take the keyboard.
        if let Some(id) = self.b3_refocus.take() {
            self.view.widget(cx, &[live_id!(board3_splash), id]).set_key_focus(cx);
        }
        if std::mem::take(&mut self.palette_refocus) {
            self.view.widget(cx, ids!(palette_search)).set_key_focus(cx);
        }
        // A23 — the board-1 editor's body likewise.
        if let Some(y) = screens::board1::take_pending_scroll() {
            self.board1_dock_ref(cx)
                .view(cx, &[live_id!(board1_splash), LiveId::from_str(screens::board1::SCROLL_ID)])
                .set_scroll_pos(cx, dvec2(0.0, y));
            self.view.redraw(cx);
        }
        DrawStep::done()
    }

    fn handle_event_unguarded(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.follow_host_style(cx);
        // #36g device round: on Android the platform marks itself packaged
        // (package_root = Some("makepad"), android.rs:3455) but the packaged
        // script-resource branch is compiled OUT for android (res.rs,
        // #[cfg(not(target_os = "android"))]), so EVERY script resource —
        // the svgs among them — silently lands CxScriptResourceData::Error
        // (the res.rs tail) and DrawSvg draws 0x0 (the phone /snap: every
        // Svg is [0,0,0,0], the shell's own chevron included). package_root
        // is pub (cx.rs:67): clearing it routes loads through load_file_direct —
        // the materialized root's absolute paths, which exist in the app's
        // files dir (the fonts already load from there). A failed svg load
        // is retried on every draw (load_svg never caches a missing
        // handle), so the icons recover on the next frame after this runs.
        #[cfg(target_os = "android")]
        {
            static PKG_ROOT_CLEARED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
            PKG_ROOT_CLEARED.get_or_init(|| {
                if cx.package_root.is_some() {
                    cx.package_root = None;
                    makepad_widgets::log!(
                        "[octoscode] package_root cleared: script resources load from the materialized root (android's packaged branch is compiled out)"
                    );
                }
            });
        }
        // A modal owns the whole wheel/trackpad event, including its backdrop
        // and scroll boundaries. Makepad's scroll hits do not consume the event,
        // so traversing the whole root also scrolls the transcript underneath.
        if matches!(event, Event::Scroll(_)) {
            // Topmost first, matching the overlay paint order. A dialog opened
            // over Settings must not scroll Settings either.
            for id in [
                live_id!(a9_dock), live_id!(surfaces_dock), live_id!(board3_dock),
                live_id!(board1_dock), live_id!(dialog_dock), live_id!(palette_dock),
                live_id!(settings_dock),
            ] {
                let dock = self.view.widget(cx, &[id]);
                if dock.visible() {
                    dock.handle_event(cx, event, scope);
                    return;
                }
            }
        }
        // A row's right-click menu is up: the arrows, Return and Escape are the
        // menu's (Escape closes only it); nothing behind it hears them.
        let menu_keys = matches!(event, Event::KeyDown(_) | Event::KeyUp(_)) && host_makepad::row_menu_up(cx);
        // Inspect selection BEFORE TextInput handles Ctrl+X. After a native
        // cut the selection is empty, which would incorrectly send pending work.
        if let Event::KeyDown(e) = event {
            if !menu_keys && e.key_code == KeyCode::KeyX && !e.is_repeat && e.modifiers.control
                && !e.modifiers.logo && !e.modifiers.alt && !e.modifiers.shift {
                let input = self.view.text_input(cx, &[live_id!(i0_composer_0)]);
                let selection = input.selection();
                let available = {
                    let b = self.bridge.lock().unwrap();
                    let u = b.ui.lock().unwrap();
                    !u.palette_open() && b.conv.as_ref().is_some_and(|c|
                        b.store.domains.composer.can_send_pending_now(&c.session_id()))
                };
                if available && input.key_focus(cx) && selection.anchor == selection.cursor {
                    self.composer_extra_tap("send_now");
                    return;
                }
            }
        }
        self.handle_sidebar_resize(cx, event);
        self.view.handle_event(cx, event, scope);
        if menu_keys {
            // A menu that went with its view (a remount) leaves the flag up: an
            // Escape that finds it still up gives the keys back.
            if matches!(event, Event::KeyDown(e) if e.key_code == KeyCode::Escape) && host_makepad::row_menu_up(cx) {
                host_makepad::forget_row_menu(cx);
            } else {
                return;
            }
        }
        // A right-click: a chat row's menu (`chat_menu_press`). The shell
        // hands this window only a press it is in front for.
        if let Event::MouseDown(e) = event {
            if e.button.contains(MouseButton::SECONDARY) {
                self.chat_menu_press(cx, (e.abs.x, e.abs.y));
            }
        }
        // A29 — a scroll in the transcript, or a press inside it, ends the
        // aside's tail hold (the person is reading back or opening a row).
        if let Some(at) = self.tail_hold {
            let list = self.view.portal_list(cx, ids!(timeline_list));
            let rect = list.area().rect(cx);
            let pressed = match event {
                Event::MouseDown(e) => rect.contains(e.abs),
                Event::TouchUpdate(e) => e
                    .touches
                    .iter()
                    .any(|t| t.state == makepad_widgets::makepad_platform::event::finger::TouchState::Start && rect.contains(t.abs)),
                _ => false,
            };
            if pressed || list.user_scroll_travel() != at {
                self.tail_hold = None;
            }
        }
        if !self.started {
            self.started = true;
            self.start(cx);
            // A25: read the notification permission and the window's focus.
            attention::start(cx);
            self.sync_labels(cx);
        }
        // A Mac sheet's list, laid out: its scroll area ends on a row.
        if self.row_edge_frame.is_event(event).is_some() && self.end_scroll_on_a_row(cx) {
            self.sync_labels(cx);
        }
        match event {
            Event::Signal => {
                // #32h item 1: drain the card taps the NAV global enqueued
                // (eval thread) into the same router the native chrome uses.
                let taps: Vec<String> = NAV_QUEUE.lock().unwrap().drain(..).collect();
                for t in taps {
                    if self.dialog_events.contains(&t) {
                        continue; // A5: routed by the dialog's clicked() path
                    }
                    // A Mac list row's right-click menu: the row's own event.
                    if let Some(ev) = t.strip_prefix("menu:") {
                        makepad_widgets::log!("[octoscode] row menu: {ev}");
                        let (base, row) = screens::taps::split_row(ev);
                        self.perform_action(cx, base, row.unwrap_or(0));
                        continue;
                    }
                    makepad_widgets::log!("[octoscode] nav route: {t}");
                    self.perform_screen_action(&t, None);
                }
                // A5 — a known slash command submitted from the composer runs
                // locally (flow.rs queues it; it never reaches the model).
                for (row, args) in screens::palette::take_queued() {
                    makepad_widgets::log!("[octoscode] queued command run: row {row}");
                    self.run_palette_row(cx, row, &args);
                }
                self.sync_labels(cx);
                // A finished job (a row's download or preview, a fold's fetch)
                // wakes the UI here: its rows re-lower when they are drawn.
                self.view.redraw(cx);
            }
            // #28e3 item 1: track the window width — the responsive layout
            // (center min 420, review overlay when narrow, sidebar hidden
            // below 760) re-derives in `sync_chrome`.
            Event::WindowGeomChange(ev) => {
                self.window_w = ev.new_geom.inner_size.x;
                self.window_h = ev.new_geom.inner_size.y;
                if crate::desk::active() && screens::board3::host::open_dialog() == Some(screens::board3::host::Dialog::Launch)
                    && screens::launch::is_no_profile(&screens::launch::snapshot()) && screens::onboarding::menu_open()
                {
                    self.perform_action(cx, "b3.onb.menu.close", 0);
                    self.sync_labels(cx);
                }
                self.sync_chrome(cx);
            }
            // A25: a notice fires only while the window is not focused, and
            // focus acknowledges (use-attention.ts:49-55).
            Event::WindowLostFocus(_) => attention::focus(cx, false),
            Event::WindowGotFocus(_) => {
                attention::focus(cx, true);
                self.view.redraw(cx);
            }
            // A25: the click walks' hooks (the instrument's /event?data=).
            Event::Custom(data) => {
                if attention::test_hook(cx, data) {
                    self.view.redraw(cx);
                }
            }
            // A25 (use-attention.ts:60): withdraw the notice on the way out.
            Event::Shutdown => attention::dispose(cx),
            // A7: the code block's "Copied" second is over — redraw so the
            // row re-lowers with "Copy".
            Event::Timer(te) if self.code_copy_timer.is_timer(te).is_some() => {
                self.view.redraw(cx);
            }
            // A26: a toast is due to leave.
            Event::Timer(_) if self.toast_timer_fired(cx, event) => {}
            // A30: the peer dock's elapsed clock.
            Event::Timer(_) if self.peer_dock_timer_fired(cx, event) => {}
            Event::Actions(actions) => {
                // A25: the OS's notification answers (makepad posts them as
                // actions): the permission, a failed post, and a click — the
                // platform brought the app forward; open the notice's Session.
                if let Some(session) = attention::handle_actions(cx, actions) {
                    self.open_attention_session(cx, &session);
                }
                // A7: a markdown link press opens ONLY an absolute http(s) /
                // mailto URL (`MarkdownBody.tsx:20-37` `safeUrlTransform`;
                // the display pass already turned every other link into
                // text, this is the second fence at the navigation itself).
                for action in actions.iter() {
                    if let Some(wa) = action.as_widget_action() {
                        if let MarkdownAction::LinkNavigated { url, .. } = wa.cast() {
                            match markdown::safe_link_url(&url) {
                                Some(safe) => {
                                    makepad_widgets::log!("[octoscode] link: open {safe}");
                                    cx.open_url(&safe, OpenUrlInPlace::No);
                                }
                                None => makepad_widgets::log!("[octoscode] link refused (not http/https/mailto)"),
                            }
                        }
                    }
                }
                // #A2: board 1's events — the dock's controls and inputs, the
                // always-mounted entries (the Connect screen's pairing link,
                // the Settings rows) and the platform's QR answer.
                let board1_events = screens::board1::collect(cx, &self.view, &self.board1_controls, actions);
                let board1_acted = !board1_events.is_empty();
                for (action, value) in board1_events {
                    self.perform_board1(cx, &action, value.as_deref());
                }
                if board1_acted {
                    let dock = self.board1_dock_ref(cx);
                    let faces = screens::board1::live_visibility();
                    for (id, shown) in &faces {
                        dock.widget(cx, &[live_id!(board1_splash), LiveId::from_str(id)]).set_visible(cx, *shown);
                    }
                    if !faces.is_empty() {
                        self.view.redraw(cx);
                    }
                }
                // Card #21c item 5: the ONE composer is the mounted #16
                // component. Its own input is a real `TextInput` (id
                // `i0_composer_0` inside the mounted tree); its `changed` action
                // is the `composer.draft` binding (the component's own
                // `service-actions.json` declares exactly that behavior).
                if let Some(text) = self
                    .view
                    .text_input(cx, &[live_id!(i0_composer_0)])
                    .changed(actions)
                {
                    // #36g item 2: on Android the IME commits Enter as a
                    // newline character INSIDE the text (KEYCODE_ENTER rarely arrives as
                    // a key event — the device swallowed it). The web
                    // composer SENDS on bare Enter and only newlines via
                    // Alt+Enter / Ctrl+J (ComposerInput.tsx:237-243), so a
                    // trailing newline IS the send gesture: strip it and
                    // submit.
                    let (text, submit) = match text.strip_suffix('\n') {
                        Some(stripped) => (stripped.to_owned(), true),
                        None => (text, false),
                    };
                    // Card #28e item 5: "/" typed into an EMPTY composer opens
                    // the command palette (board 4 frame 3).
                    if text == "/" {
                        if let Ok(mut u) = self.bridge.lock().unwrap().ui.lock() {
                            u.set_palette_open(true);
                        }
                    }
                    // A5 — while the draft is a slash command the palette
                    // filters by it (the web's `commandSuggestions(draft)`);
                    // typing a plain prompt over an open palette dismisses it.
                    {
                        let open = self
                            .bridge
                            .lock()
                            .unwrap()
                            .ui
                            .lock()
                            .map(|u| u.palette_open())
                            .unwrap_or(false);
                        if text.trim_start().starts_with('/') {
                            screens::palette::set_query(&text);
                            self.fit_palette_list(cx);
                            // A Mac's composer is the one field typing here.
                            if open && !crate::desk::active() {
                                self.view
                                    .text_input(cx, &[live_id!(palette_search)])
                                    .set_text(cx, &text);
                            }
                        } else if open && !text.is_empty() {
                            if let Ok(mut u) = self.bridge.lock().unwrap().ui.lock() {
                                u.set_palette_open(false);
                            }
                            screens::palette::set_query("");
                        }
                    }
                    self.bridge.lock().unwrap().ui.lock().unwrap().set_draft_inner(text.clone());
                    // A7: the unsent text survives a restart (drafts.rs).
                    if let Some(session) = { self.bridge.lock().unwrap().store.active_session() } {
                        drafts::save(&session, &text);
                    }
                    // The widget is the source here: remember what it holds
                    // so the external-sync below never writes back over it.
                    self.composer_synced = Some(text.clone());
                    makepad_widgets::log!("[octoscode] draft synced: {} chars", text.len());
                    if submit {
                        makepad_widgets::log!(
                            "[octoscode] composer newline -> submit (IME Enter)"
                        );
                        self.perform_action(cx, bindings::ACTION_SUBMIT, 0);
                    }
                }
                if self.view.button(cx, ids!(refresh)).clicked(actions) {
                    self.perform_action(cx, "session.refresh", 0);
                }
                // #32h item 1 (L4): route the mounted card's wired taps into
                // the screens' tables — the ButtonAction from inside the
                // splash was in this very actions vec, but nothing queried it.
                // #35b: dispatch each tap to the resolver that OWNS its id
                // (`taps::owner_of`). setup-01's ids belong to connect::resolve;
                // every other docked card authors conversation/chrome ids
                // (setup-11's `error.reload`/`error.copy_diagnostics`), which
                // `perform_screen_action` would resolve to Unhandled. The
                // one-owner routing inside perform_action is unchanged.
                // #35d: clone the tap list before the loop — the taps are
                // borrowed from self, and `perform_action` now takes &mut self
                // (it needs `cx` for the clipboard), so the immutable borrow
                // would otherwise span the call (E0502). The list is a handful
                // of (id, action) pairs and only changes on a remount.
                // A1: the Connect card's FIELDS — their typed text reaches the
                // board-2 table (`input.server` live validation, `input.token`
                // for the connect). Before A1 nothing read them, so every
                // Connect went out with an empty token.
                let connect_inputs = self.connect_inputs.clone();
                for (id, ev) in &connect_inputs {
                    if let Some(text) = self
                        .view
                        .text_input(cx, &[live_id!(screen_splash), *id])
                        .changed(actions)
                    {
                        // A11: an edited Server/Access token is the web's
                        // identity change — the discovery offer goes.
                        screens::discovery::note_identity_edit();
                        self.perform_screen_action(ev, Some(&text));
                    }
                    if self
                        .view
                        .text_input(cx, &[live_id!(screen_splash), *id])
                        .returned(actions)
                        .is_some()
                    {
                        // Enter in either field connects (the web's form submit).
                        self.perform_screen_action("connect", None);
                    }
                }
                // A1: the token field's eye (show / hide the typed token).
                if !self.connect_inputs.is_empty()
                    && self
                        .view
                        .button(cx, &[live_id!(screen_splash), live_id!(connect_eye)])
                        .clicked(actions)
                {
                    self.token_visible = !self.token_visible;
                    makepad_widgets::log!(
                        "[octoscode] connect: token {}",
                        if self.token_visible { "shown" } else { "masked" }
                    );
                    self.apply_token_visibility(cx);
                }
                let screen_taps = self.screen_taps.clone();
                for (id, ev) in &screen_taps {
                    if self
                        .view
                        .button(cx, &[live_id!(screen_splash), *id])
                        .clicked(actions)
                    {
                        makepad_widgets::log!("[octoscode] card tap: {ev}");
                        match screens::taps::owner_of(ev) {
                            screens::taps::Owner::Connect => {
                                self.perform_screen_action(ev, None);
                            }
                            screens::taps::Owner::Action => {
                                // #FX1 — the row the tapped control addresses.
                                // It is NOT the widget name and NOT a guessed
                                // default: the shared wiring path stamped it
                                // onto the action id from the card's own control
                                // naming (`taps::row_of`), because `screen_taps`
                                // carries (widget, action) and no row at all.
                                // A control with no row suffix keeps the old
                                // behaviour (row 0), which is correct for every
                                // single-shot control.
                                let (base, row) = screens::taps::split_row(ev);
                                self.perform_action(cx, base, row.unwrap_or(0));
                            }
                        }
                    }
                }
                // A5 — the open dialog's taps (`screens::dialog::Mounted::taps`),
                // routed through the same one-owner table; a per-row control
                // carries its row as the shared `#<row>` suffix.
                let dialog_taps = self.dialog_taps.clone();
                for (id, ev) in &dialog_taps {
                    if self
                        .view
                        .button(cx, &[live_id!(dialog_splash), *id])
                        .clicked(actions)
                    {
                        makepad_widgets::log!("[octoscode] dialog tap: {ev}");
                        let (base, row) = screens::taps::split_row(ev);
                        self.perform_action(cx, base, row.unwrap_or(0));
                    }
                }
                // A4 — the open board-3 dialog's taps: the same shared path
                // (`wired_taps` published them; `split_row` decodes the #FX1
                // row suffix), routed to the one owner via perform_action.
                let b3_taps = self.b3_taps.clone();
                for (id, ev) in &b3_taps {
                    if self
                        .view
                        .button(cx, &[live_id!(board3_splash), *id])
                        .clicked(actions)
                    {
                        makepad_widgets::log!("[octoscode] board3 tap: {ev}");
                        let (base, row) = screens::taps::split_row(ev);
                        self.perform_action(cx, base, row.unwrap_or(0));
                    }
                }
                // A9 — the open A9 surface's taps and its search input.
                self.a9_actions(cx, actions);
                // A26 — the error toasts' ×.
                self.toast_actions(cx, actions);
                // A30 — the sidebar peer dock's taps.
                self.peer_dock_actions(cx, actions);
                // A12 — the connection banner's Retry now / Disconnect.
                self.link_actions(cx, actions);
                // A6 — the conversation surfaces' taps, inputs and the
                // header's Chat | Trajectory tabs.
                self.surfaces_actions(cx, actions);
                // A5 — the Skills dialog's registry search: Enter in its box
                // searches (the web's form submit); the reply re-lowers it.
                if let Some((q, _)) = self
                    .view
                    .text_input(cx, &[LiveId::from_str(screens::dialog::SKILLS_QUERY_INPUT)])
                    .returned(actions)
                {
                    self.search_skills(cx, q);
                }
                // A5 — Enter in a create form's field submits it.
                if let Some(form) = screens::dialog::pending_form() {
                    let returned = form.fields.iter().any(|(id, _, _)| {
                        let wid = LiveId::from_str(&screens::dialog::form_input_id(form.dialog, id));
                        self.view.text_input(cx, &[wid]).returned(actions).is_some()
                    });
                    if returned {
                        let values = self.dialog_form_values(cx, &form);
                        if !crate::desk::active() || screens::dialog::form_ready(&form, &values) {
                            self.submit_dialog_form(cx);
                        }
                    }
                    if crate::desk::active() {
                        let typed = form.fields.iter().any(|(id, _, _)| {
                            let wid = LiveId::from_str(&screens::dialog::form_input_id(form.dialog, id));
                            self.view.text_input(cx, &[wid]).changed(actions).is_some()
                        });
                        if typed {
                            let values = self.dialog_form_values(cx, &form);
                            let ready = screens::dialog::form_ready(&form, &values);
                            for (face, shown) in [("ff_submit_on", ready), ("ff_submit_off", !ready)] {
                                let wid = LiveId::from_str(&screens::dialog::form_input_id(form.dialog, face));
                                self.view.widget(cx, &[wid]).set_visible(cx, shown);
                            }
                            // The reason beside an off default says what is still to fill in (E7 5).
                            let wants = screens::dialog::form_wants(&form, &values);
                            let wid = LiveId::from_str(&screens::dialog::form_input_id(form.dialog, "ff_reason"));
                            self.view.widget(cx, &[wid]).set_visible(cx, wants.is_some());
                            if let Some(words) = wants {
                                let lid = LiveId::from_str(&screens::dialog::form_input_id(form.dialog, "ff_reason_label"));
                                self.view.label(cx, &[lid]).set_text(cx, crate::i18n::tr(words));
                            }
                            self.view.redraw(cx);
                        }
                    }
                }
                // A5 — a palette row runs its command on click; the search
                // field filters like the slash draft does.
                if let Some(q) = self
                    .view
                    .text_input(cx, &[live_id!(palette_search)])
                    .changed(actions)
                {
                    screens::palette::set_query(&q);
                    self.fit_palette_list(cx);
                    self.view.redraw(cx);
                }
                let palette_list = self.view.portal_list(cx, ids!(palette_list));
                let mut palette_hit: Option<usize> = None;
                for (item_id, item) in palette_list.items_with_actions(actions) {
                    if item.button(cx, ids!(palette_row_hit)).clicked(actions) {
                        palette_hit = Some(item_id);
                    }
                }
                if let Some(pos) = palette_hit {
                    let rows = {
                        let b = self.bridge.lock().unwrap();
                        screens::palette::suggestions(&b.store, &screens::palette::query_text())
                    };
                    if let Some(&row) = rows.get(pos) {
                        makepad_widgets::log!("[octoscode] palette row {pos} clicked");
                        self.run_palette_row(cx, row, "");
                    }
                }
                // A4 — the dialog's text inputs: `changed` updates the live
                // value (filters re-apply by visibility, no remount);
                // `returned` runs the field's primary action.
                let b3_inputs = self.b3_inputs.clone();
                let mut b3_dirty = false;
                for (id, key) in &b3_inputs {
                    let input = self.view.text_input(cx, &[live_id!(board3_splash), *id]);
                    if let Some(text) = input.changed(actions) {
                        screens::board3::host::input_changed(key, &text);
                        b3_dirty = true;
                    }
                    if input.returned(actions).is_some() {
                        let store = { self.bridge.lock().unwrap().store.clone() };
                        let outcome = screens::board3::host::input_returned(key, &store);
                        makepad_widgets::log!("[octoscode] board3 return in {key} -> {outcome:?}");
                        if crate::desk::active() && screens::board3::host::take_blur() {
                            cx.set_key_focus(Area::Empty);
                        }
                        self.board3_outcome(cx, outcome);
                        b3_dirty = true;
                    }
                }
                if b3_dirty {
                    let store = { self.bridge.lock().unwrap().store.clone() };
                    self.board3_visibility(cx, &store);
                }
                // A7 — the composer extras' controls (fluid.rs
                // `composer_extras`): Steer now / remove the queued prompt,
                // Check status / Continue without it.
                for (id, which) in [
                    (live_id!(queue_steer_hit), "steer"),
                    (live_id!(queue_send_now_hit), "send_now"),
                    (live_id!(queue_draft_hit), "queue_draft"),
                    (live_id!(queue_remove_hit), "remove"),
                    (live_id!(recovery_check_hit), "check"),
                    (live_id!(recovery_continue_hit), "continue"),
                ] {
                    if self.view.button(cx, &[live_id!(queue_splash), id]).clicked(actions) {
                        self.composer_extra_tap(which);
                    }
                }
                // n12g (E10 3): an attached image's x in the composer (a desktop's).
                for i in 0..screens::media::MAX_TURN_IMAGES {
                    let id = LiveId::from_str(&format!("composer_att_remove_{i}"));
                    if self.view.button(cx, &[live_id!(queue_splash), id]).clicked(actions) {
                        makepad_widgets::log!("[octoscode] composer attachment {i} removed");
                        self.perform_action(cx, "b3.img.remove", i);
                        self.sync_composer_extras(cx);
                    }
                }
                // A29 — the aside's Close and its collapse chevron
                // (screens/btw.rs), owned by screens::sessions' `aside.*`.
                for (id, action) in [
                    (live_id!(btw_aside_close_hit), "aside.dismiss"),
                    (live_id!(btw_aside_toggle_hit), "aside.toggle"),
                ] {
                    if self.view.button(cx, &[live_id!(aside_splash), id]).clicked(actions) {
                        makepad_widgets::log!("[octoscode] aside control: {action}");
                        self.perform_action(cx, action, 0);
                        self.sync_aside(cx);
                        self.view.redraw(cx);
                    }
                }
                // A4 — the session strip opens the Session settings pane.
                if self
                    .strip_row_ref(cx)
                    .button(cx, &[live_id!(strip_splash), live_id!(b3_strip_tap)])
                    .clicked(actions)
                {
                    makepad_widgets::log!("[octoscode] strip tap");
                    self.perform_action(cx, "b3.strip.settings", 0);
                }
                // A4 — the sidebar footer's Fleet entry. A hidden Button still
                // reports MouseUp, so the click counts only while the sidebar
                // dock is shown.
                if self.view.widget(cx, ids!(sidebar_dock)).visible()
                    && self.view.button(cx, ids!(history_nav_hit)).clicked(actions)
                {
                    makepad_widgets::log!("[octoscode] sidebar: history");
                    self.perform_action(cx, "b3.open.switcher", 0);
                    // A destination closes the phone drawer (a no-op on the
                    // desktop column).
                    self.perform_action(cx, "drawer.close", 0);
                }
                if self.view.widget(cx, ids!(sidebar_dock)).visible()
                    && self.view.button(cx, ids!(fleet_nav_hit)).clicked(actions)
                {
                    makepad_widgets::log!("[octoscode] sidebar: fleet");
                    // On a desktop the row is the way in and the way back.
                    let action = if crate::desk::fleet_is_selected() { "b3.close" } else { "b3.open.fleet" };
                    self.perform_action(cx, action, 0);
                    // A destination closes the phone drawer (a no-op on the
                    // desktop column).
                    self.perform_action(cx, "drawer.close", 0);
                }
                // A4 — the image picker's answer (screen 10), and the folder panel's.
                for action in actions.iter() {
                    match action.downcast_ref::<FileDialogAction>() {
                        Some(FileDialogAction::FileSelected { id, paths }) if *id == live_id!(b3_images) => {
                            makepad_widgets::log!("[octoscode] board3 images chosen: {}", paths.len());
                            // n12g (E10 3): a desktop's + attaches what the panel chose to the
                            // composer itself (no sheet); they go up with the message.
                            if crate::desk::active() && std::mem::take(&mut self.plus_picking) {
                                let conv = { self.bridge.lock().unwrap().conv.clone() };
                                if let Some(conv) = conv {
                                    screens::board3::host::attach_chosen(&conv, paths);
                                }
                                self.sync_composer_extras(cx);
                                continue;
                            }
                            if std::mem::take(&mut self.plus_picking) {
                                let conv = { self.bridge.lock().unwrap().conv.clone() };
                                if let Some(out) = conv.and_then(|conv| screens::board3::host::command("images", "", &conv)) {
                                    self.board3_outcome(cx, out);
                                }
                            }
                            screens::board3::host::files_chosen(paths);
                        }
                        Some(FileDialogAction::FileCancelled { id }) if *id == live_id!(b3_images) => {
                            self.plus_picking = false;
                        }
                        Some(FileDialogAction::FolderSelected(path)) if screens::board1::take_folder_panel() => {
                            for work in screens::board1::folder_chosen(&path.to_string_lossy()) {
                                self.perform_board1_work(cx, work);
                            }
                        }
                        Some(FileDialogAction::FolderCancelled) => {
                            screens::board1::take_folder_panel();
                        }
                        _ => {}
                    }
                }
                // The #16 `new-chat` component, and the host hit target laid over
                // it.
                //
                // #35c: the component draws its OWN Button over the host target
                // (`/d`: i0_newchat_1 [66,139,225,76] over new_chat_hit
                // [66,142,225,70]), and makepad gives the press to the first
                // widget in traversal order containing the point — so the host
                // target underneath never fires. #35b's "declare the host target
                // first" fix was measured NOT to work (2f69122, reverted
                // 795dcb2), so order is not the lever.
                //
                // The lever is that the host CAN query a widget inside the
                // mounted Splash: the composer already does exactly this
                // (`text_input(cx, &[live_id!(i0_composer_0)]).changed(...)`
                // below reads a component-owned widget's action). So route the
                // COMPONENT's own Button, the way #32h/#35b route card taps,
                // and keep the host target as the no-component fallback.
                let new_chat_clicked = self.view.button(cx, ids!(new_chat_hit)).clicked(actions)
                    // i0_newchat_0/_1 are the component root's own children
                    // (`/d` 68 nodes: i0_newchat > i0_newchat_0 > i0_newchat_1);
                    // query each by id so whichever one owns the press routes it.
                    || self.view.button(cx, &[live_id!(i0_newchat_0)]).clicked(actions)
                    || self.view.button(cx, &[live_id!(i0_newchat_1)]).clicked(actions)
                    || self.view.button(cx, &[live_id!(i0_newchat)]).clicked(actions);
                if new_chat_clicked {
                    makepad_widgets::log!("[octoscode] new_chat clicked");
                    self.perform_action(cx, bindings::ACTION_NEW_CHAT, 0);
                }
                // A Mac's refused new chat: Try Again opens it again, as its
                // sidebar row would (`flow::RowClick::Reopen`).
                if crate::desk::active() && self.view.button(cx, ids!(new_chat_retry)).clicked(actions) {
                    let index = {
                        let b = self.bridge.lock().unwrap();
                        let active = b.store.active_session();
                        b.store.sessions().iter().position(|s| Some(&s.id) == active.as_ref())
                    };
                    makepad_widgets::log!("[octoscode] new chat: Try Again (row {index:?})");
                    if let Some(index) = index {
                        self.perform_action(cx, "session.open", index);
                    }
                }
                if crate::desk::active() && self.view.button(cx, ids!(history_retry)).clicked(actions) {
                    let index = {
                        let b = self.bridge.lock().unwrap();
                        let active = b.store.active_session();
                        b.store.sessions().iter().position(|s| Some(&s.id) == active.as_ref())
                    };
                    if let Some(index) = index {
                        self.perform_action(cx, "session.open", index);
                    }
                }
                // The composer's send control. While a turn is running the same
                // control is STOP (scene 08 / Codex) and sends `turn/interrupt`
                // (the L1 fix); otherwise it submits the draft.
                if self.view.button(cx, ids!(send_hit)).clicked(actions) {
                    let (live, stop) = {
                        let b = self.bridge.lock().unwrap();
                        let ctx = bindings::Ctx::new(&b.store, &b.ui);
                        let live = bindings::query(&ctx, "turn.active")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        let active = b.ui.lock().unwrap().active_turn();
                        (live, screens::board3::seats::stop_state(&b.store, active.as_deref()))
                    };
                    makepad_widgets::log!("[octoscode] send_hit clicked (live={live}, stop={stop:?})");
                    use screens::board3::seats::StopState;
                    match (live, stop) {
                        // A10 — Starting… / Stopping… are inert (the web's
                        // disabled TurnStopButton): nothing is sent.
                        (true, StopState::Starting | StopState::Stopping) => {}
                        // No interrupt offered: the arrow queues the draft.
                        (true, StopState::Unavailable) => self.perform_action(cx, bindings::ACTION_SUBMIT, 0),
                        (true, _) => self.perform_action(cx, bindings::ACTION_INTERRUPT, 0),
                        (false, _) => self.perform_action(cx, bindings::ACTION_SUBMIT, 0),
                    }
                }
                // A10 — the composer's two seats (web `SessionControlBar`):
                // the approval pill (permission seat) opens the permission
                // menu — a dangerous preset goes through its confirmation,
                // never a blind cycle — and the model label (model seat)
                // opens the model menu.
                // While a lost connection re-dials a Mac's seats stay, dimmed: no menu.
                let seats_live = !crate::desk::active() || { self.bridge.lock().unwrap().store.is_live() };
                if self.view.button(cx, ids!(approval_pill_hit)).clicked(actions) && seats_live {
                    makepad_widgets::log!("[octoscode] permission seat clicked");
                    let out = screens::board3::host::open(screens::board3::host::Dialog::Permission);
                    self.board3_outcome(cx, out);
                }
                if self.view.button(cx, ids!(model_seat_hit)).clicked(actions) && seats_live {
                    makepad_widgets::log!("[octoscode] model seat clicked");
                    let out = screens::board3::host::open(screens::board3::host::Dialog::ModelMenu);
                    self.board3_outcome(cx, out);
                }
                // The composer's `+` opens Turn images (board 3 screen 10) for
                // this Session through the same command arm `/images` takes
                // (board3::host::command), never touching the draft; offline
                // it is refused like the palette row. The mic is not wired to
                // a protocol method yet; it stays a hit target.
                if self.view.button(cx, ids!(plus_hit)).clicked(actions) {
                    makepad_widgets::log!("[octoscode] composer plus clicked: turn images");
                    if crate::desk::active() && !self.refuse_palette_offline(cx, "/images") {
                        // A Mac's + opens the file panel straight away (Mail, Messages);
                        // Turn images opens with what was chosen, and nothing opens on Cancel.
                        self.plus_picking = true;
                        self.board3_outcome(cx, screens::board3::host::Outcome::PickFiles);
                    } else if !crate::desk::active() && !self.refuse_palette_offline(cx, "/images") {
                        let conv = { self.bridge.lock().unwrap().conv.clone() };
                        if let Some(out) = conv.and_then(|conv| screens::board3::host::command("images", "", &conv)) {
                            self.board3_outcome(cx, out);
                        }
                    }
                }
                // Card #21 §3 — the per-item controls. A row click is routed
                // WITH its item id (the same `items_with_actions` contract the
                // makepad examples use).
                // A3 (board 2): every chrome click — the header (menu,
                // Review, Settings), the sidebar (New chat, search, modes,
                // sort, the tree's rows / groups / "⋯", Add workspace), the
                // workspace menu, Settings and the Stop dialog — routed
                // through the one-owner tables (`chrome::Intent`).
                self.handle_chrome(cx, actions);
                let timeline_list = self.view.portal_list(cx, ids!(timeline_list));
                let (live, rows) = {
                    let b = self.bridge.lock().unwrap();
                    let ctx = bindings::Ctx::new(&b.store, &b.ui);
                    let live = bindings::query(&ctx, "turn.active")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let folded = b.ui.lock().unwrap().folded_turns();
                    // A4 + A1: board-3 rows composed over A1's folded base rows.
                    let menu_folds = crate::desk::unified();
                    let rows = screens::board3::rows::timeline_folded_with_menu(&b.store, live, &folded, menu_folds);
                    (live, rows)
                };
                let _ = live;
                for (item_id, item) in timeline_list.items_with_actions(actions) {
                    let Some(trow) = rows.get(item_id) else { continue };
                    let row = match trow {
                        screens::board3::rows::TRow::Base(row) => row,
                        other => {
                            // A4 — a board-3 transcript row: its own controls
                            // (Download / Preview / a fold) through the shared
                            // tap path, else the row's primary action.
                            let store = { self.bridge.lock().unwrap().store.clone() };
                            let dsl = screens::board3::rows::lower(other, &store);
                            let mut routed = false;
                            for (name, ev) in screens::taps::wired_taps(&dsl) {
                                if item.button(cx, &[LiveId::from_str(&name)]).clicked(actions) {
                                    makepad_widgets::log!("[octoscode] transcript row tap: {ev}");
                                    // A6: an opened fold reveals its grown body.
                                    if ev.starts_with("b3.think.block.") {
                                        screens::surfaces::reveal_item(item_id);
                                    }
                                    let (base, r) = screens::taps::split_row(&ev);
                                    self.perform_action(cx, base, r.unwrap_or(0));
                                    // The row re-lowers when it is drawn: a fold's
                                    // state lives outside the store's change feed.
                                    self.view.redraw(cx);
                                    routed = true;
                                }
                            }
                            if !routed && item.button(cx, ids!(row_hit)).clicked(actions) {
                                if let Some(ev) = screens::board3::rows::primary_action(other) {
                                    makepad_widgets::log!("[octoscode] transcript row: {ev}");
                                    let (base, r) = screens::taps::split_row(&ev);
                                    self.perform_action(cx, base, r.unwrap_or(0));
                                }
                            }
                            continue;
                        }
                    };
                    // A1: the copy control is the icon itself (the row no
                    // longer carries a full-width hit target).
                    if row.kind == components::ItemKind::AnswerActions
                        && item.button(cx, ids!(answer_copy_hit)).clicked(actions)
                    {
                        // A1: the copy control writes ITS turn's answer
                        // (the Markdown source) to the clipboard; the
                        // routed `answer.copy` effect was a no-op.
                        let text = {
                            let b = self.bridge.lock().unwrap();
                            screen::answer_text(&b.store, row.turn.as_deref())
                        };
                        cx.copy_to_clipboard(&text);
                        makepad_widgets::log!(
                            "[octoscode] {}: {} chars to the clipboard",
                            components::action_for(row.kind, "copy").unwrap_or("answer.copy"),
                            text.chars().count()
                        );
                        continue;
                    }
                    // A7: a code block's Copy (`code_copy_<k>`, fluid.rs
                    // `code_block`) writes THAT block's trimmed code
                    // (`CodeBlock.tsx:45`) and reads "Copied" for a second.
                    if row.kind == components::ItemKind::AssistantProse {
                        let blocks = {
                            let b = self.bridge.lock().unwrap();
                            let ctx = bindings::Ctx::new(&b.store, &b.ui);
                            components::prose_code_blocks(&ctx, row.index, row.turn.as_deref())
                        };
                        let mut copied = false;
                        for (k, text) in blocks {
                            if item.button(cx, &[LiveId::from_str(&format!("code_copy_{k}"))]).clicked(actions) {
                                cx.copy_to_clipboard(&text);
                                {
                                    let b = self.bridge.lock().unwrap();
                                    let key = components::prose_row_key(row.index, row.turn.as_deref());
                                    b.ui.lock().unwrap().note_code_copied(&key, k);
                                }
                                makepad_widgets::log!(
                                    "[octoscode] code.copy: block {k} of row {}: {} chars to the clipboard",
                                    row.index,
                                    text.chars().count()
                                );
                                self.code_copy_timer = cx.start_timeout(
                                    flow::FlowUi::CODE_COPIED_FOR.as_secs_f64() + 0.05,
                                );
                                copied = true;
                            }
                        }
                        if copied {
                            self.view.redraw(cx);
                            continue;
                        }
                    }
                    // A1: each clickable row's own header hit (fluid.rs).
                    let clicked = match row.kind {
                        components::ItemKind::WorkedFor => item.button(cx, ids!(worked_hit)).clicked(actions),
                        components::ItemKind::ToolCell => item.button(cx, ids!(tool_hit)).clicked(actions),
                        _ => false,
                    };
                    if !clicked {
                        continue;
                    }
                    match row.kind {
                        // A1: the "Worked for" header folds / unfolds its
                        // turn's tool group (`answer.expand`, the disclosure
                        // the worked-for row owns — UI-local, per turn).
                        components::ItemKind::WorkedFor => {
                            if let Some(turn) = row.turn.as_deref() {
                                let folded = {
                                    let b = self.bridge.lock().unwrap();
                                    let mut u = b.ui.lock().unwrap();
                                    u.toggle_turn_fold(turn)
                                };
                                makepad_widgets::log!(
                                    "[octoscode] answer.expand: turn {turn} tools {}",
                                    if folded { "folded" } else { "shown" }
                                );
                                self.view.redraw(cx);
                            }
                        }
                        // A1: a tool row discloses ITS OWN call's output — the
                        // row's turn + ordinal resolve the call id (the flow's
                        // global `tools[index]` named another turn's call).
                        components::ItemKind::ToolCell => {
                            let key = {
                                let b = self.bridge.lock().unwrap();
                                let ctx = bindings::Ctx::new(&b.store, &b.ui);
                                components::tool_key(&ctx, row.index, row.turn.as_deref())
                            };
                            let open = {
                                let b = self.bridge.lock().unwrap();
                                let mut u = b.ui.lock().unwrap();
                                u.toggle_expanded(&key)
                            };
                            makepad_widgets::log!(
                                "[octoscode] tool.toggle: {key} {}",
                                if open { "open" } else { "closed" }
                            );
                            // A6: an opened tool row reveals its grown body.
                            if open {
                                screens::surfaces::reveal_item(item_id);
                            }
                            self.view.redraw(cx);
                        }
                        _ => {}
                    }
                }
                // Card #28e — the board-4 chrome controls. #40b: the sidebar
                // header's closed-state openers route the same toggles.
                // A3: the header's Review / Settings openers and the
                // Settings close route through `handle_chrome` above.
                if self.view.button(cx, ids!(review_toggle_hit)).clicked(actions)
                    || self.view.button(cx, ids!(review_close)).clicked(actions)
                {
                    self.perform_action(cx, "review.toggle", 0);
                }
                // #34a row 165 — the drawer's General section carries the
                // server connection action (product.spec.ts:1435). The native
                // Disconnect flips the store's connection row to Offline —
                // the same state the transport-loss path sets — and logs;
                // never a silent no-op.
                // A9: Settings > Connection's Disconnect / Forget server route
                // through the chrome intents (`a9.leave.*`, a9_host): they
                // close the transport for real and ask first when work would
                // be lost.
                // #31a -> A3: the <760 menu trigger now lives in the header
                // and opens the drawer (`drawer.open`, handle_chrome).
                self.sync_labels(cx);
            }
            // Card #31e — the keyboard surface routes through the ONE
            // resolver (`screens::keys::resolve`); every rule cites its web
            // source there. #28e's chrome chords are preserved in the table.
            // #36g device round: the 6T never sees a key event for the
            // keyboard's Enter and the IME commits no trailing newline (the
            // /log shows draft synced 1..8 then send_hit clicked, no submit
            // line). The platform route that DOES fire:
            // performEditorAction (MakepadInputConnection.java:832) ->
            // onImeEditorAction -> android.rs constructs Event::ImeAction
            // (:1491-1492). The action button on the single-line composer IS
            // Enter (the web: bare Enter submits, ComposerInput.tsx:237-243).
            // Android-only: desktop submits via KeyDown ReturnKey already.
            // The chat rename field's Done saves it, as its Return does.
            #[cfg(target_os = "android")]
            Event::ImeAction(_) if self.chat_rename_owns_keys() => {
                let store = { self.bridge.lock().unwrap().store.clone() };
                let typed = screens::sidebar::chat_title();
                self.rename_chat(&store, &typed);
                self.sync_chrome(cx);
                self.view.redraw(cx);
            }
            #[cfg(target_os = "android")]
            Event::ImeAction(_) => {
                // Bind the value FIRST: the tail expression's temporary
                // FlowUi guard borrows through `b`, so it outlives the
                // inner block where `b` drops (E0597 on the android target
                // — the desktop cfg never compiled this arm).
                let palette_open = {
                    let b = self.bridge.lock().unwrap();
                    let open = b.ui.lock().unwrap().palette_open();
                    open
                };
                if palette_open {
                    makepad_widgets::log!("[octoscode] ime action ignored (palette open)");
                } else {
                    makepad_widgets::log!("[octoscode] ime action -> submit (IME Enter)");
                    self.perform_action(cx, bindings::ACTION_SUBMIT, 0);
                }
            }
            // A4 — a file dropped on the open images dialog selects it (the
            // same draft path as the picker; screen 10).
            Event::Drag(e)
                if screens::board3::host::open_dialog()
                    == Some(screens::board3::host::Dialog::Images) =>
            {
                *e.response.lock().unwrap() = DragResponse::Copy;
            }
            Event::Drop(e)
                if screens::board3::host::open_dialog()
                    == Some(screens::board3::host::Dialog::Images) =>
            {
                let paths: Vec<std::path::PathBuf> = e
                    .items
                    .iter()
                    .filter_map(|item| match item {
                        DragItem::FilePath { path, .. } => Some(std::path::PathBuf::from(path)),
                        _ => None,
                    })
                    .collect();
                makepad_widgets::log!("[octoscode] board3 images dropped: {}", paths.len());
                screens::board3::host::files_chosen(&paths);
                self.sync_labels(cx);
            }
            // A24 — the phone's Back (the phone shell turns Escape, Android's
            // Back key and its floating Back into `BackPressed`) steps out of
            // the open surface as Escape does on the desktop; untaken when
            // nothing closed, so the phone still leaves the app from the chat.
            Event::BackPressed { handled } if !handled.get() => {
                if self.back_steps_out(cx) {
                    handled.set(true);
                }
            }
            // On a desktop a question before something goes for good answers
            // Cancel to Return, its default, and to Escape.
            Event::KeyDown(e)
                if crate::desk::active()
                    && screens::settings::snapshot().stop_pending
                    && matches!(e.key_code, KeyCode::ReturnKey | KeyCode::NumpadEnter | KeyCode::Escape) =>
            {
                self.perform_action(cx, "server.stop.cancel", 0);
                self.sync_chrome(cx);
                self.view.redraw(cx);
            }
            Event::KeyDown(e)
                if crate::desk::active()
                    && screens::a9_settings::pending().is_some()
                    && matches!(e.key_code, KeyCode::ReturnKey | KeyCode::NumpadEnter) =>
            {
                self.a9_escape(cx);
            }
            // The New Chat alert: Return answers its default, Try Again.
            Event::KeyDown(e)
                if crate::desk::active()
                    && screens::start_alert::pending().is_some()
                    && matches!(e.key_code, KeyCode::ReturnKey | KeyCode::NumpadEnter) =>
            {
                self.perform_action(cx, screens::start_alert::ACTION_RETRY, 0);
            }
            // A setup menu owns its navigation keys until a choice or Escape.
            Event::KeyDown(e)
                if crate::desk::active()
                    && screens::board3::host::open_dialog() == Some(screens::board3::host::Dialog::Launch)
                    && screens::launch::is_no_profile(&screens::launch::snapshot())
                    && screens::onboarding::menu_open()
                    && matches!(e.key_code, KeyCode::ArrowUp | KeyCode::ArrowDown | KeyCode::ReturnKey | KeyCode::NumpadEnter | KeyCode::Escape) =>
            {
                match e.key_code {
                    KeyCode::ArrowUp => self.perform_action(cx, "b3.onb.menu.up", 0),
                    KeyCode::ArrowDown => self.perform_action(cx, "b3.onb.menu.down", 0),
                    KeyCode::ReturnKey | KeyCode::NumpadEnter => {
                        if let Some(i) = screens::onboarding::menu_cursor() {
                            self.perform_action(cx, "b3.onb.pick", i);
                        }
                    }
                    KeyCode::Escape => self.perform_action(cx, "b3.onb.menu.close", 0),
                    _ => {}
                }
                self.sync_labels(cx);
                self.view.redraw(cx);
            }
            // n11o (E9 5): the interval's unit menu owns its keys while it is up:
            // the arrows move its highlight, Return picks, Escape closes only the menu.
            Event::KeyDown(e)
                if crate::desk::active()
                    && screens::dialog::current().is_some()
                    && screens::dialog::unit_menu().is_some()
                    && screens::dialog::pending_form().is_some_and(|f| f.unit.is_some())
                    && matches!(e.key_code, KeyCode::ArrowUp | KeyCode::ArrowDown | KeyCode::ReturnKey | KeyCode::NumpadEnter | KeyCode::Escape) =>
            {
                let pick = screens::dialog::unit_cursor().map(|u| format!("{}{u}", screens::dialog::ACTION_FORM_UNIT));
                let action = match e.key_code {
                    KeyCode::ArrowUp => screens::dialog::ACTION_FORM_UNIT_CURSOR_UP.to_owned(),
                    KeyCode::ArrowDown => screens::dialog::ACTION_FORM_UNIT_CURSOR_DOWN.to_owned(),
                    KeyCode::ReturnKey | KeyCode::NumpadEnter => pick.unwrap_or_else(|| screens::dialog::ACTION_FORM_UNIT_MENU.to_owned()),
                    _ => screens::dialog::ACTION_FORM_UNIT_MENU.to_owned(),
                };
                makepad_widgets::log!("[octoscode] key {:?} -> {action}", e.key_code);
                self.perform_action(cx, &action, 0);
            }
            Event::KeyDown(e)
                if crate::desk::active()
                    && matches!(e.key_code, KeyCode::ReturnKey | KeyCode::NumpadEnter | KeyCode::Escape)
                    && screens::board3::host::destructive_question().is_some()
                    && (e.key_code == KeyCode::Escape || !self.sheet_field_focused(cx)) =>
            {
                if let Some(cancel) = screens::board3::host::destructive_question() {
                    self.perform_action(cx, cancel, 0);
                }
                self.sync_labels(cx);
            }
            Event::KeyDown(e)
                if crate::desk::active()
                    && matches!(e.key_code, KeyCode::ReturnKey | KeyCode::NumpadEnter | KeyCode::Escape)
                    && screens::dialog::current().is_some()
                    // Escape is every question's Cancel; Return is only when Cancel is the default.
                    && screens::dialog::pending_confirm().is_some_and(|c| e.key_code == KeyCode::Escape || screens::dialog::confirm_destroys(&c)) =>
            {
                self.perform_action(cx, screens::dialog::ACTION_CANCEL, 0);
            }
            // A Mac's default: Return answers a sheet's blue button.
            Event::KeyDown(e)
                if crate::desk::active()
                    && matches!(e.key_code, KeyCode::ReturnKey | KeyCode::NumpadEnter)
                    && self.sheet_return(cx) => {}
            // #A2: while a board-1 dialog is open its fields own the
            // keyboard — Return must not submit the composer's draft and "/"
            // must not open the palette. Escape steps back (the web's
            // ModalSurface `onEscape`).
            Event::KeyDown(e) if screens::board1::is_open() => {
                if e.key_code == KeyCode::Escape {
                    let back = screens::board1::escape_action();
                    self.perform_board1(cx, back, None);
                    self.sync_labels(cx);
                }
            }
            // A5 — while a dialog is open it owns the keyboard (the web's
            // ModalSurface): Escape closes it (`onEscape`); Return must not
            // submit the composer's draft and "/" must not open the palette
            // behind it (its own fields still take their keys).
            Event::KeyDown(e) if screens::dialog::current().is_some() => {
                if e.key_code == KeyCode::Escape {
                    makepad_widgets::log!("[octoscode] key Escape -> dialog close");
                    self.perform_action(cx, screens::dialog::ACTION_CLOSE, 0);
                }
            }
            // A9 — Escape closes the open A9 surface (`onEscape`); while one
            // is open it owns the keyboard (no palette / submit behind it).
            Event::KeyDown(e) if a9_host::escape_owned() => {
                if e.key_code == KeyCode::Escape {
                    self.a9_escape(cx);
                }
            }
            Event::KeyDown(e) if e.key_code == KeyCode::Escape
                && screens::board3::host::is_open() =>
            {
                // A4 — Escape closes the open board-3 dialog first
                // (`ui/ModalSurface.tsx` onEscape), never interrupting a turn.
                if crate::desk::active() && screens::board3::host::on_note_form() {
                    self.perform_action(cx, "b3.mem.add.cancel", 0);
                } else if crate::desk::active() && screens::board3::host::on_research_form() {
                    self.perform_action(cx, "b3.research.list", 0);
                } else if crate::desk::active() && screens::board3::host::fleet_menu_open() {
                    self.perform_action(cx, "b3.fleet.lane.toggle", 0);
                } else {
                    screens::board3::host::close();
                }
                makepad_widgets::log!("[octoscode] board3 closed (Escape)");
                self.sync_labels(cx);
            }
            // A Mac's list sheet: the arrows move its selection, Delete asks to
            // delete the selected row (never while one of its fields types).
            Event::KeyDown(e)
                if crate::desk::active()
                    && !e.modifiers.logo
                    && !e.modifiers.alt
                    && !e.modifiers.control
                    && matches!(e.key_code, KeyCode::ArrowUp | KeyCode::ArrowDown | KeyCode::Delete | KeyCode::Backspace)
                    && screens::board3::host::list_key(list_step(e.key_code)).is_some()
                    && !self.sheet_field_focused(cx) =>
            {
                if let Some(event) = screens::board3::host::list_key(list_step(e.key_code)) {
                    let (base, row) = screens::taps::split_row(event);
                    self.perform_action(cx, base, row.unwrap_or(0));
                }
                self.sync_labels(cx);
            }
            // A6 — Escape closes the task detail (`TaskDetailDialog.tsx:33`).
            Event::KeyDown(e) if e.key_code == KeyCode::Escape && screens::surfaces::detail_open() => {
                makepad_widgets::log!("[octoscode] task detail closed (Escape)");
                self.perform_action(cx, "cv.detail.close", 0);
            }
            // A chat rename in its sidebar row owns the keyboard: its field
            // takes Return (save) and Escape (cancel) itself; no takeover
            // key, shortcut or composer submit acts behind it.
            Event::KeyDown(_) if self.chat_rename_owns_keys() => {}
            // A30 — ⌥Y / ⌥N on the sidebar peer dock's focused row (its
            // drawn approval); suppressed in a text field or a dialog.
            Event::KeyDown(e) if self.peer_dock_key(cx, e) => {}
            // A6 — the takeover's keys: Y/S/N/D on the approval card, Enter /
            // arrows / Space on the question card (a consumed key stops here).
            Event::KeyDown(e) if self.surfaces_key(cx, e) => {}
            // A4 — board-3 screen 12: the composer's Vim subset
            // (`ComposerInput.tsx:160-235`). A consumed key stops here (the
            // web's preventDefault); any other key reaches the resolver below.
            Event::KeyDown(e) if self.board3_vim_key(cx, e) => {}
            Event::TextInput(te) if te.was_paste && self.board3_vim_paste(cx, te) => {}
            Event::KeyDown(e) => {
                // A7 — §8 shortcut suppression (`shortcut-suppression.ts`):
                // a parity chord (Alt+A / Alt+P / Alt+D) never fires while the
                // key focus is in a text input or a dialog is open — the
                // control keeps its key (no action, no focus steal).
                if let Some(chord) = screens::keys::match_parity_shortcut(
                    e.key_code,
                    e.modifiers.control,
                    e.modifiers.alt,
                    e.modifiers.logo,
                ) {
                    let facts = self.shortcut_facts(cx);
                    if screens::keys::parity_suppressed(chord, facts, false) {
                        makepad_widgets::log!("[octoscode] shortcut {chord:?} suppressed ({facts:?})");
                        return;
                    }
                    match chord {
                        // `App.tsx:1110-1125`: Alt+D opens Fleet (its
                        // dispatch / availability notice).
                        screens::keys::ParityShortcut::FocusDispatch => {
                            makepad_widgets::log!("[octoscode] shortcut Alt+D -> fleet");
                            if !crate::desk::hosted() {
                                self.perform_action(cx, "b3.open.fleet", 0);
                            }
                            self.sync_labels(cx);
                            return;
                        }
                        // A30 — `App.tsx:1110-1117`: Alt+P folds the
                        // sidebar peer dock (a30_host.rs).
                        screens::keys::ParityShortcut::TogglePeerDock => {
                            self.toggle_peer_dock(cx);
                            return;
                        }
                        screens::keys::ParityShortcut::ShowApproval => {}
                    }
                }
                // A Mac's menu chords, where nothing modal holds the keyboard.
                if crate::desk::active() && e.modifiers.logo && !e.modifiers.alt && !self.shortcut_facts(cx).in_dialog {
                    let action = match (e.key_code, e.modifiers.shift, e.modifiers.control) {
                        (KeyCode::KeyN, false, false) => Some("new_chat"),
                        (KeyCode::KeyF, false, false) => Some("search.open"),
                        (KeyCode::KeyO, false, false) => Some("workspace.add"),
                        (KeyCode::Comma, false, false) => Some("settings.toggle"),
                        (KeyCode::KeyS, false, true) => Some(if screens::sidebar::snapshot().rail { "sidebar.expand" } else { "sidebar.collapse" }),
                        (KeyCode::KeyE, false, true) => Some("cv.fold.expand_all"),
                        (KeyCode::KeyC, false, true) => Some("cv.fold.collapse_all"),
                        _ => None,
                    };
                    if let Some(action) = action {
                        makepad_widgets::log!("[octoscode] menu chord -> {action}");
                        if action == "settings.toggle" {
                            let ui = self.bridge.lock().unwrap().ui.clone();
                            ui.lock().unwrap().toggle_settings();
                        } else {
                            self.perform_action(cx, action, 0);
                        }
                        self.sync_labels(cx);
                        self.view.redraw(cx);
                        return;
                    }
                }
                // A3: Escape closes the top-most chrome surface first.
                if e.key_code == KeyCode::Escape && self.escape_chrome(cx) {
                    return;
                }
                let (ui, store, conv) = {
                    let b = self.bridge.lock().unwrap();
                    (b.ui.clone(), b.store.clone(), b.conv.clone())
                };
                let (palette_open, turn_active, draft_empty) = {
                    let u = ui.lock().unwrap();
                    (u.palette_open(), u.turn_active(), u.draft().is_empty())
                };
                // Y/S/N gate on the AUTHORITATIVE pending list — the store's
                // approval domain, where the client's `approval/requested`
                // handler lands pushed cards — or the flow's own flag
                // (module-driven transports). The FlowUi flag alone missed
                // server-pushed cards (the first live drive's dead Y).
                // A20: THIS Session's showing approval only (the FlowUi flag
                // could be raised by another Session's request).
                let approval_pending = crate::screens::keys::oldest_pending_id(&store).is_some();
                // #P4f2 row 7: the SHOWING approval's diff preview id, from the
                // same FIFO row the decision keys answer, so `D` and Y/S/N can
                // never act on different cards.
                let approval_preview = crate::screens::keys::preview_id(&store);
                let action = crate::screens::keys::resolve(
                    e.key_code,
                    e.modifiers.shift,
                    e.modifiers.control,
                    e.modifiers.alt,
                    e.modifiers.logo,
                    palette_open,
                    approval_pending,
                    approval_preview,
                    turn_active,
                    draft_empty,
                );
                use crate::screens::keys::KeyAction;
                // The per-binding receipt: /log names every resolved key (the
                // docs/keyboard.md table's live evidence).
                makepad_widgets::log!("[octoscode] key {:?} -> {:?}", e.key_code, action);
                let mut open_changed = false;
                // A10 — the diff review opens after the match (it needs
                // `&mut self`): Some(true) = an approval's preview, Some(false)
                // = the Review shortcut's toggle.
                let mut diff_review: Option<bool> = None;
                match action {
                    KeyAction::PaletteClose => {
                        ui.lock().unwrap().set_palette_open(false);
                        open_changed = true;
                    }
                    KeyAction::PaletteToggle => {
                        ui.lock().unwrap().toggle_palette();
                        open_changed = true;
                    }
                    // "/"-open is IDEMPOTENT (set true): the composer's
                    // changed-action may perform the same open (#28e item 5).
                    KeyAction::PaletteOpen => {
                        ui.lock().unwrap().set_palette_open(true);
                        open_changed = true;
                    }
                    KeyAction::PaletteMove(dir) => {
                        // The screen's table owns the semantics; the shell
                        // only names the action id (one-owner).
                        let ctx = crate::bindings::Ctx::new(&store, &ui);
                        // usize::MAX casts to -1: the table's rem_euclid walk.
                        let idx = if dir < 0 { usize::MAX } else { 1 };
                        let _ = crate::screens::palette::resolve("palette.move", idx, &ctx);
                        open_changed = true;
                    }
                    KeyAction::PaletteRun => {
                        // A5 — Enter runs the HIGHLIGHTED suggestion (the
                        // filtered menu's active option) through the row's
                        // own effect; the web closes the listbox on run.
                        // A slash draft with ARGUMENTS shows no menu (the
                        // web's `commandSuggestions`): Enter submits it, and
                        // the command layer runs it locally (flow.rs).
                        let _ = &conv;
                        match crate::screens::palette::selected_suggestion(&store) {
                            Some(row) => self.run_palette_row(cx, row, ""),
                            None => {
                                ui.lock().unwrap().set_palette_open(false);
                                let draft = ui.lock().unwrap().draft();
                                // A5: a slash draft no row matches still goes
                                // to the command layer (it runs a board-3
                                // command or reports an unknown one). A11:
                                // so does a PATH-shaped draft — a prompt.
                                if crate::screens::palette::enter_without_suggestion_submits(&draft) {
                                    self.perform_action(cx, bindings::ACTION_SUBMIT, 0);
                                } else {
                                    makepad_widgets::log!(
                                        "[octoscode] palette run: no command matches {draft:?}"
                                    );
                                }
                            }
                        }
                        open_changed = true;
                    }
                    // Handled before TextInput so selecting and cutting never
                    // becomes an interrupt after the selection collapses.
                    KeyAction::SendPendingNow => {}
                    KeyAction::ComposerSubmit | KeyAction::ComposerQueue => {
                        let queue_only = action == KeyAction::ComposerQueue;
                        if queue_only && !self.view.text_input(cx, &[live_id!(i0_composer_0)]).key_focus(cx) {
                            return;
                        }
                        // :237-243 — the bare Enter sends the draft (the same
                        // production path the composer's send affordance takes).
                        // A1: and re-follows the latest turn, like the send click.
                        self.follow_latest(cx);
                        let handle = self.runtime.as_ref().map(|rt| rt.handle().clone());
                        match (handle, conv) {
                            (Some(handle), Some(conv)) => {
                                handle.spawn(async move {
                                    let result = if queue_only { conv.queue_composer().await } else { conv.submit_composer().await };
                                    if let Err(e) = result {
                                        makepad_widgets::log!("[octoscode] submit dropped: {e}");
                                        screens::toasts::failed(screens::toasts::Op::Send, &e.to_string());
                                    }
                                });
                            }
                            // A12 — no conversation: Enter used to do nothing
                            // at all (the judge tour's typed /review, /undo …).
                            // The banner says it was not sent; the text stays.
                            _ => self.refuse_no_conversation(cx, bindings::ACTION_SUBMIT),
                        }
                    }
                    KeyAction::Interrupt => {
                        // :245-252 — Esc with a live turn interrupts it: the
                        // SAME action as the Stop button (A22: one resolver,
                        // one performer, `actions::perform_turn`).
                        if let (Some(rt), Some(conv)) = (self.runtime.as_ref(), conv) {
                            let effect = {
                                let ctx = bindings::Ctx::new(&store, &ui);
                                actions::resolve(bindings::ACTION_INTERRUPT, 0, &ctx)
                            };
                            rt.spawn(async move {
                                if let Some(Err(e)) = actions::perform_turn(effect, &conv).await {
                                    ::log::warn!("octoscode: turn.interrupt: {e}");
                                    screens::toasts::failed(screens::toasts::Op::Stop, &e.to_string());
                                }
                            });
                        }
                    }
                    // ApprovalPanel.tsx:46-54 — the keyboard decides the
                    // pending approval over the production wire
                    // (`approval/respond`, the r5-turn recording's grammar).
                    KeyAction::ApprovalApproveRequest
                    | KeyAction::ApprovalApproveSession
                    | KeyAction::ApprovalDenyRequest => {
                        // A20 (parity row 250): the keyboard decides through
                        // the card's OWN production path (`cv.approval.*` ->
                        // surfaces::perform -> the ledger's preflight), so it
                        // answers only the approval of the Session on screen,
                        // to its recorded owner, on its generation — never
                        // the oldest approval of ANY Session with this
                        // Session's id (what a bare `y` typed in Session Y
                        // did to Session X's approval).
                        let _ = conv;
                        // The web's card answers keys only while the focus is
                        // inside it (`ApprovalPanel.tsx:30-56`, the panel's own
                        // onKeyDown): a key typed into a dialog or a text field
                        // above the card is typing, never a decision.
                        let facts = self.shortcut_facts(cx);
                        if facts.target_is_text_input || facts.in_dialog || crate::screens::board3::host::is_open() {
                            makepad_widgets::log!("[octoscode] keyboard decision ignored: the key belongs to {facts:?}");
                            return;
                        }
                        match crate::screens::keys::oldest_pending_id(&store) {
                            Some(_) => {
                                let cv = match action {
                                    KeyAction::ApprovalApproveRequest => "cv.approval.once",
                                    KeyAction::ApprovalApproveSession => "cv.approval.session",
                                    _ => "cv.approval.deny",
                                };
                                self.perform_action(cx, cv, 0);
                            }
                            None => ::log::warn!("octoscode: keyboard decision: no approval of this Session"),
                        }
                    }
                    // #P4f2 row 7 — `ApprovalPanel.tsx:45`: D opens the diff
                    // review for the SHOWING approval. Hand the preview id to
                    // the review screen (the same `diff/preview/get` production
                    // path `ScopeCycle` uses), then reveal it. A non-diff
                    // approval never reaches here: `resolve` returns `Ignore`
                    // when the id is absent, like the web's `&& previewId`.
                    KeyAction::ApprovalReviewDiff(preview_id) => {
                        crate::screens::review::set_preview_id(preview_id);
                        let _ = conv;
                        diff_review = Some(true);
                    }
                    // registry.ts:614 — the parity shortcut resolves; the
                    // approval surface it reveals lands with the approval
                    // Stage-C screen (logged, never silent).
                    KeyAction::ShowApproval => {
                        makepad_widgets::log!(
                            "[octoscode] Alt+A show-approval (pending={approval_pending})"
                        );
                    }
                    KeyAction::ReviewToggle => {
                        diff_review = Some(false);
                    }
                    KeyAction::SettingsToggle => {
                        ui.lock().unwrap().toggle_settings();
                    }
                    KeyAction::Ignore => {}
                }
                match diff_review {
                    Some(true) => self.open_diff_review(cx),
                    Some(false) => self.toggle_diff_review(cx),
                    None => {}
                }
                if open_changed {
                    self.sync_labels(cx);
                    if crate::desk::active() {
                        self.palette_keyboard(cx);
                    }
                    // The palette's rows (and the highlight that follows the
                    // LIVE selection) draw in `draw_walk` — an explicit redraw
                    // or the move paints only on some future frame.
                    self.view.redraw(cx);
                }
            }
            _ => {}
        }
    }
}

// #32h item 1: the lowered cards' tap targets emit `on_click: || { NAV(t:
// "connect") }` (octoscript-makepad lib.rs:450) and NAV is "a global the
// host registers" (fork lib.rs:359) — nobody did. An unregistered global
// evaluates to NIL (kit.rs:141-143), so every card tap silently did
// nothing: no connection, no log (the phone symptom). The callback runs on
// the eval thread: log, enqueue, wake; the Signal arm drains into the SAME
// router the native chrome uses (perform_screen_action → the screens'
// table → Effect::Connect).
static NAV_QUEUE: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A5 — see [`screens::owned_after_router`].
fn screen_owned(action: &str) -> bool {
    screens::owned_after_router(action)
}

/// Register the native UI without a shell or AppModule host.
pub fn register_widgets(vm: &mut ScriptVm) {
    // The Mac look on a desktop, before any template or lowering reads it.
    desk::note_style(vm);
    // #32f: seed the design root from the host's files dir BEFORE any
    // design read — register() itself reads the component ledger below
    // (`components::log_resolutions`), and on the phone root() would
    // otherwise bake the unwritable temp fallback into the OnceLock
    // (the device log: "no HOME and no host files dir — falling back").
    // Same source OctoSense's ai-host uses (`Host::platform(
    // cx.get_data_dir())` -> /data/user/0/<pkg>/files/octos-home).
    crate::design::set_host_dir(vm.cx_mut().get_data_dir());
    // Bundled apps resolve their design tree and faces from the embedded files.
    crate::design::set_packaged(vm.cx_mut().package_root.is_some());
    // #32h item 1: the lowered cards' buttons emit `on_click: || { NAV(t:
    // "…") }` (fork lib.rs:450) and NAV is "a global the host registers"
    // (fork lib.rs:359) — nobody did. An unregistered global evaluates to
    // NIL (kit.rs:141-143), so every card tap silently did nothing: no
    // connection, no log (the phone symptom). The callback runs on the
    // eval thread: log + enqueue + wake; the Event::Signal arm drains
    // into the SAME router the native chrome taps use.
    let nav = octoscript_render::add_global_fn(
        vm,
        &[(live_id!(t), makepad_widgets::ScriptValue::NIL)],
        |vm, a| {
            let t = octoscript_render::string_prop(vm, a, live_id!(t)).unwrap_or_default();
            makepad_widgets::log!("[octoscode] nav tap: {t}");
            NAV_QUEUE.lock().unwrap().push(t);
            SignalToUI::set_ui_signal();
            makepad_widgets::ScriptValue::NIL
        },
    );
    vm.set_injected_global(live_id!(NAV), nav);
    // #M1: the recents store is installed from RUST, before the DSL is
    // evaluated — see `init_recents_persistence` for why it cannot live in
    // the `script_mod!` body (it is not DSL, and `#{ … }` fails too because
    // `script_mod!` splices a script expression, not a unit block).
    init_recents_persistence();
    // A3: the board-2 chrome templates (`mod.widgets.Oc*`) must exist
    // before the shell's own DSL below instantiates them.
    chrome::script_mod(vm);
    // A7: `A7CodeLines` (the highlighted code body) before any row names it.
    code_view::script_mod(vm);
    // A28: the diff review's code-run templates (`B3DiffCode`, `B3DiffNum`).
    screens::board3::diff_review::script_mod(vm);
    script_mod(vm);
    // Card #21b: the design/kit vocabulary every lowered #16 component names
    // (`DesignSurface`, `KitButton`, …) must be in THIS VM — the isolate the
    // shell hosts the module in (`module_host.rs:133` allocates it, then
    // calls `register(vm)`/`create(vm, ..)` inside it). `register_vocabulary`
    // below uses `register_splash_isolate_mod`, which only reaches isolates
    // allocated AFTER it, so it cannot reach ours; register directly, exactly
    // as `beauty-host` does in the App's own `script_mod`
    // (`beauty.rs:356-364`).
    octoscript_widgets::design::script_mod(vm);
    octoscript_widgets::kit::script_mod(vm);
    desk::register_vocabulary(vm);
    // Card #15b: the same vocabulary, process-wide, for any OTHER isolate
    // (the tests and the card probes lower there).
    l0_host::register_vocabulary();
    // Card #21b: log what the RUNNING app resolves at startup
    // (`id -> path -> on-disk|placeholder`), so a capture's `/log` proves
    // which components root the launched process used — the test harness
    // passing from the repo root proved nothing.
    components::log_resolutions();
}

/// Create the standalone root view and its conversation state.
pub fn create_view(vm: &mut ScriptVm) -> WidgetRef {
    let value = script_eval!(vm, {
        use mod.widgets.*
        OctoscodeView {}
    });
    let root = WidgetRef::script_from_value(vm, value);
    // Inject the bridge into the widget's `#[rust]` field.
    let bridge = Arc::new(Mutex::new(Bridge {
        conv: None,
        store: Arc::new(Store::new()),
        ui: Arc::new(Mutex::new(FlowUi::default())),
        screens: Arc::new(Mutex::new(screens::connect::ConnectUi::default())),
    }));
    if let Some(mut view) = root.borrow_mut::<OctoscodeView>() {
        view.bridge = bridge;
    }
    root
}
