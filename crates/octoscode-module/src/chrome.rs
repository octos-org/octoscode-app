//! A3 — the app chrome for board 2 (design/stage-a/phase4-new2, operator
//! approved): the product sidebar body (New chat, Search chats, the
//! By workspace | All segmented control, the grouped tree with per-session
//! statuses, + Add workspace), the conversation header (menu trigger, title,
//! Review, Settings), the Settings surface (General / Permissions / Model /
//! Sandbox / Connection / About, with the Stop-server confirm), the new-chat
//! defaults strip and the held-by-another-client banner.
//!
//! The widgets are templates (`mod.widgets.Oc*`) evaluated BEFORE the shell's
//! own `script_mod` (lib.rs `register`), so lib.rs only instantiates them and
//! routes their clicks; every behaviour lives in the one-owner screen tables
//! (`screens::sidebar`, `screens::settings`). Layout follows the web app
//! (`ProductSidebar.module.css`, `SettingsDialog.module.css`,
//! `SettingsSurface.module.css`, `NavigationSurface.module.css`): a 280 px
//! sidebar and an 800 px centred settings dialog on desktop; below 760 px the
//! sidebar is a drawer and Settings is a full-screen sheet with an icon rail
//! (the board's phone artboards).
//!
//! Sizes are logical px; makepad `font_size` is pt, so a web `14px` is 10.5.

use makepad_widgets::*;

use crate::i18n::{tr, tr_with};

/// The absolute path of an Inter face (`resources/ux/Inter-<w>.ttf`), through
/// the materialized design root (the phone has no checkout).
pub fn face(weight: u16) -> String {
    crate::design::font_file(&format!("ux/Inter-{weight}.ttf"))
        .display()
        .to_string()
}

/// The absolute path of a chrome icon, in the ink of the startup theme
/// (`oc_<name>.svg` light, `oc_<name>-dark.svg` dark).
pub fn icon(name: &str) -> String {
    let dark = crate::screens::theme::resolved() == "dark";
    crate::design::icon_resource(&format!("oc_{name}{}.svg", if dark { "-dark" } else { "" }))
}

/// A18 — an accent TEXT ink of the startup theme (`screens::theme::SHELL_INKS`)
/// as the colour value a `#rrggbb` literal parses to (RGBA, alpha ff), so a
/// template can splice it where a literal stood: `color: #(crate::chrome::ink("link"))`.
pub fn ink(name: &str) -> ScriptValue {
    ScriptValue::from_color(rgba(&crate::screens::theme::shell_ink(name)))
}

/// `#rrggbb` -> `0xRRGGBBFF` (the script tokenizer's colour encoding).
fn rgba(hex: &str) -> u32 {
    let rgb = u32::from_str_radix(hex.trim_start_matches('#').get(0..6).unwrap_or("ff00ff"), 16).unwrap_or(0x00ff_00ff);
    (rgb << 8) | 0xff
}

script_mod! {
    use mod.prelude.widgets.*
    // The theme roles must be assigned before these templates capture them
    // (lib.rs's script_mod does the same at its top; eval is idempotent).
    #(crate::screens::theme::eval_roles(vm))

    // The Mac look on a desktop (`crate::desk`): a phone keeps the first value
    // of every `by(phone, desk)`, so its tree and metrics stay what they were.
    let desk = #(crate::desk::active())
    fn by(phone, pointer){ if desk { pointer } else { phone } }
    let svg_own = vec4(-1.0, -1.0, -1.0, -1.0)
    let mac_wash = #(crate::desk::color("wash"))
    let mac_wash_down = #(crate::desk::color("wash_down"))
    let mac_selected = #(crate::desk::color("selected"))
    let mac_sidebar = #(crate::desk::color("sidebar"))
    let mac_bar = #(crate::desk::color("bar"))
    let mac_bar_veil = #(crate::desk::color("bar_veil"))
    let mac_surface = #(crate::desk::color("surface"))
    let mac_border = #(crate::desk::color("border"))
    let mac_button = #(crate::desk::color("button"))
    let mac_segment_on = #(crate::desk::color("segment_on"))
    // Use the active phone theme's page and ink for readable sidebar states.
    let phone_muted = #(crate::desk::phone_color("muted"))
    let phone_selected = #(crate::desk::phone_color("selected"))
    let mac_switch_off = #(crate::desk::color("switch_off"))
    let mac_ring = #(crate::desk::color("ring"))
    let mac_primary = #(crate::desk::color("primary"))
    let mac_link = #(crate::desk::color("link"))
    let mac_ink = #(crate::desk::color("ink"))
    let mac_muted = #(crate::desk::color("muted"))
    let mac_danger = #(crate::desk::color("danger"))
    let mac_field = #(crate::desk::color("field"))
    // A Mac field's placeholder: the system's (E7 5).
    let mac_placeholder = #(crate::desk::color("placeholder"))
    let mac_bar_h = #(crate::desk::bar_h())
    // A menu's material and edge (E7 2), the framework's menus'.
    let mac_menu = #(crate::desk::color("menu"))
    let mac_menu_edge = #(crate::desk::color("menu_edge"))
    let OcMenuPanel = if desk {
        RoundedShadowView{new_batch: true draw_bg +: {shadow_color: #x00000052 shadow_radius: 14.0 shadow_offset: vec2(0.0, 0.0)}}
    } else {
        RoundedView{}
    }

    // While the list of chats is still reading: a Mac's one spinner idiom.
    let OcListSpinner = if desk { View{width: Fill height: Fit visible: false align: Align{x: 0.5} padding: Inset{top: 2 bottom: 6} LoadingSpinner{width: 12 height: 12}} } else { View{width: 0 height: 0 visible: false} }
    // Over a toolbar control that can't act right now.
    let OcToolbarVeil = if desk { RoundedView{width: Fill height: Fill visible: false draw_bg +: {color: mac_bar_veil border_radius: 3.0}} } else { View{width: 0 height: 0 visible: false} }

    // ---------------------------------------------------------- type + ink
    let OcFace400 = if desk { theme.font_regular.font_family } else { FontFamily{
        latin := FontMember{res: file_resource(#(crate::chrome::face(400))) asc: 0.04 desc: 0.04 weight: 400}
        cjk := FontMember{res: file_resource(#(crate::design::cjk_face_path(400))) asc: 0.0 desc: 0.0 weight: 400}
        cjk_rare := FontMember{res: crate_resource("makepad_widgets:resources/LXGWWenKaiRegular.ttf") asc: 0.0 desc: 0.0 lazy: 1}
    } }
    let OcFace500 = if desk { theme.font_regular.font_family } else { FontFamily{
        latin := FontMember{res: file_resource(#(crate::chrome::face(500))) asc: 0.04 desc: 0.04 weight: 500}
        cjk := FontMember{res: file_resource(#(crate::design::cjk_face_path(500))) asc: 0.0 desc: 0.0 weight: 500}
        cjk_rare := FontMember{res: crate_resource("makepad_widgets:resources/LXGWWenKaiRegular.ttf") asc: 0.0 desc: 0.0 lazy: 1}
    } }
    let OcFace600 = if desk { theme.font_bold.font_family } else { FontFamily{
        latin := FontMember{res: file_resource(#(crate::chrome::face(600))) asc: 0.04 desc: 0.04 weight: 600}
        cjk := FontMember{res: file_resource(#(crate::design::cjk_face_path(600))) asc: 0.0 desc: 0.0 weight: 600}
        cjk_rare := FontMember{res: crate_resource("makepad_widgets:resources/LXGWWenKaiBold.ttf") asc: 0.0 desc: 0.0 lazy: 1}
    } }

    // The shell's own labels (lib.rs: the brand, the autonomy sections) use
    // the same faces through these roles.
    mod.theme.oc_text_brand = TextStyle{font_family: OcFace600 font_size: 12.75 line_spacing: 1.2}
    mod.theme.oc_text_row = TextStyle{font_family: OcFace400 font_size: 9.75 line_spacing: 1.25}
    mod.theme.oc_text_caps = TextStyle{font_family: OcFace500 font_size: 8.25 line_spacing: 1.2}

    // A label: Inter 14px, primary ink, no padding (the stock Label pads).
    let OcLabel = Label{
        width: Fit height: Fit padding: 0 clip_y: by(true, false)
        // The stock Label flow does not wrap here (measured: only an
        // explicit wrap flow breaks a long help line).
        flow: Right{wrap: true}
        draw_text +: {
            color: theme.color_fg_app
            text_style: TextStyle{font_family: OcFace400 font_size: by(10.5, 9.75) line_spacing: 1.25}
        }
    }
    let OcMuted = Label{
        width: Fit height: Fit padding: 0 clip_y: by(true, false)
        flow: Right{wrap: true}
        draw_text +: {
            color: theme.color_text_muted
            text_style: TextStyle{font_family: OcFace400 font_size: by(9.75, 9.0) line_spacing: 1.3}
        }
    }
    let OcMedium = Label{
        width: Fit height: Fit padding: 0 clip_y: by(true, false)
        flow: Right{wrap: true}
        draw_text +: {
            color: theme.color_fg_app
            text_style: TextStyle{font_family: OcFace500 font_size: by(10.5, 9.75) line_spacing: 1.25}
        }
    }
    let OcStrong = Label{
        width: Fit height: Fit padding: 0 clip_y: by(true, false)
        flow: Right{wrap: true}
        draw_text +: {
            color: theme.color_fg_app
            text_style: TextStyle{font_family: OcFace600 font_size: by(12.75, 11.25) line_spacing: 1.2}
        }
    }

    // A transparent hit target with a quiet hover (works on both themes).
    // Dotted `draw_bg.*` keys: a `draw_bg +: {}` merge does NOT override a
    // Button's uniforms here (the face kept the theme's grey bevel).
    let OcHit = Button{
        width: Fill height: Fill text: "" padding: 0 margin: 0
        // No hover tint: a synthesized click (the instrument, a phone tap)
        // never sends hover-out, so a tint would stick on the last clicked
        // row; the press tint is enough feedback.
        draw_bg.color: #00000000
        draw_bg.color_hover: by(#00000000, mac_wash)
        draw_bg.color_down: by(#8080801F, mac_wash_down)
        draw_bg.color_focus: #00000000
        draw_bg.color_disabled: #00000000
        draw_bg.color_2: #00000000
        draw_bg.color_2_hover: by(#00000000, mac_wash)
        draw_bg.color_2_down: by(#8080801F, mac_wash_down)
        draw_bg.color_2_focus: #00000000
        draw_bg.color_2_disabled: #00000000
        draw_bg.border_size: 0.0
        draw_bg.border_radius: by(8.0, 3.0)
        draw_bg.border_color: #00000000
        draw_bg.border_color_hover: #00000000
        draw_bg.border_color_down: #00000000
        draw_bg.border_color_focus: #00000000
        draw_bg.border_color_disabled: #00000000
        draw_bg.border_color_2: #00000000
        draw_bg.border_color_2_hover: #00000000
        draw_bg.border_color_2_down: #00000000
        draw_bg.border_color_2_focus: #00000000
        draw_bg.border_color_2_disabled: #00000000
    }
    // The same, with no hover tint (for hits laid over drawn chrome).
    let OcHitQuiet = OcHit{
        draw_bg.color_hover: #00000000
        draw_bg.color_2_hover: #00000000
        draw_bg.color_down: #8080801A
        draw_bg.color_2_down: #8080801A
    }

    // A source list's row: a Mac's sidebar does not answer a hover, only the
    // press and the selection (identical to OcHit on a phone).
    let OcRowHit = OcHit{
        draw_bg.color_hover: #00000000
        draw_bg.color_2_hover: #00000000
    }

    // A full-window backdrop hit (a scrim's "click outside"): every face and
    // stroke state transparent, no press tint either.
    mod.widgets.OcBackdrop = OcHit{
        draw_bg.color_down: #00000000
        draw_bg.color_2_down: #00000000
        draw_bg.border_radius: 1.0
    }

    // A round icon button's hit (the drawer's and the dock's close).
    mod.widgets.OcHitRound = OcHit{draw_bg.border_radius: by(16.0, 3.0)}

    // A 28+ px square icon button: the svg centred under a transparent hit.
    let OcIconButton = View{
        width: 32 height: 32 flow: Overlay align: Align{x: 0.5 y: 0.5}
        icon := Svg{
            width: 18 height: 18 animating: false
            draw_svg.svg: file_resource(#(crate::chrome::icon("x_fg")))
            draw_svg.preserve_viewbox: true
        }
    }

    // ----------------------------------------------------- shared controls
    // A toggle: two pre-coloured tracks + a knob that sits left (off) or right
    // (on); the host flips the four layers' visibility (no runtime colours).
    let OcToggle = View{
        // The hit is 44x32 (>= 28 px both ways); the drawn track is 40x24.
        // On a desktop: a Mac's small switch, 28x16 on a 28-point row.
        width: by(44, 32) height: by(32, 28) flow: Overlay align: Align{x: by(0.5, 1.0) y: 0.5}
        View{
            width: by(40, 28) height: by(24, 16) flow: Overlay
            tg_off := RoundedView{width: Fill height: Fill draw_bg +: {color: by(#(crate::chrome::ink("track")), mac_switch_off) border_radius: by(12.0, 4.0)}}
            // A26: the accent fill follows the display palette.
            tg_on := RoundedView{width: Fill height: Fill visible: false draw_bg +: {color: #(crate::chrome::ink("accent")) border_radius: by(12.0, 4.0)}}
            tg_knob_off := View{
                width: Fill height: Fill align: Align{x: 0.0 y: 0.5} padding: Inset{left: by(2, 1)}
                RoundedView{width: by(20, 14) height: by(20, 14) draw_bg +: {color: #FFFFFF border_radius: by(10.0, 3.5) border_size: 0.5 border_color: #0000001F}}
            }
            tg_knob_on := View{
                width: Fill height: Fill align: Align{x: 1.0 y: 0.5} padding: Inset{right: by(2, 1)} visible: false
                RoundedView{width: by(20, 14) height: by(20, 14) draw_bg +: {color: #FFFFFF border_radius: by(10.0, 3.5)}}
            }
        }
        tg_hit := OcHitQuiet{draw_bg.border_radius: by(12.0, 4.0)}
    }

    // A radio dot: an off ring, an on ring with its centre dot.
    let OcRadio = View{
        width: by(18, 14) height: by(18, 14) flow: Overlay align: Align{x: 0.5 y: 0.5}
        rd_off := RoundedView{width: by(18, 14) height: by(18, 14) draw_bg +: {color: by(theme.color_bg_app, mac_button) border_radius: by(9.0, 3.5) border_size: by(1.5, 1.0) border_color: by(#C7C7CC, mac_ring)}}
        rd_on := View{
            width: by(18, 14) height: by(18, 14) flow: Overlay align: Align{x: 0.5 y: 0.5} visible: false
            RoundedView{width: by(18, 14) height: by(18, 14) draw_bg +: {color: by(theme.color_bg_app, #(crate::chrome::ink("accent"))) border_radius: by(9.0, 3.5) border_size: by(1.5, 0.0) border_color: #(crate::chrome::ink("accent"))}}
            RoundedView{width: by(8, 6) height: by(8, 6) draw_bg +: {color: by(#(crate::chrome::ink("accent")), #FFFFFF) border_radius: by(4.0, 1.5)}}
        }
    }

    // One segment of a segmented control: a white "selected" pill (toggled by
    // the host), the label in both inks, and the hit.
    let OcSegment = View{
        width: 64 height: Fill flow: Overlay align: Align{x: 0.5 y: 0.5}
        sg_pill := RoundedView{
            width: Fill height: Fill visible: false
            draw_bg +: {color: by(theme.color_bg_app, mac_segment_on) border_radius: by(7.0, 2.5) border_size: by(0.5, 1.0) border_color: by(#0000001A, mac_border)}
        }
        sg_text_on := OcMedium{text: "" visible: false draw_text +: {text_style +: {font_size: by(9.75, 9.0)}}}
        sg_text_off := OcLabel{text: "" draw_text +: {color: by(phone_muted, mac_ink) text_style +: {font_size: by(9.75, 9.0)}}}
        // On a Mac the 24-point segment takes a press across its 28-point track.
        sg_hit := OcHitQuiet{margin: Inset{top: by(0, -2) bottom: by(0, -2)} draw_bg.border_radius: by(7.0, 2.5)}
    }

    // A hairline (a painted 1 px rule; SolidView, so no SDF rounding eats it).
    let OcRule = SolidView{width: Fill height: 1 draw_bg +: {color: theme.color_outset_1}}

    // =========================================================== SIDEBAR
    // The sidebar BODY: New chat, the search field, the mode/sort row and the
    // tree. The shell's `threads_column` (lib.rs) owns the brand row above it
    // and the autonomy sections + the Add-workspace footer below it.
    let OcMatchTail = if desk { OcLabel{width: Fill max_lines: 1 text_overflow: TextOverflow.Ellipsis} } else { OcLabel{} }
    let OcMatchHit = if desk { OcLabel{draw_text +: {color: #1c1c1d}} } else { OcLabel{} }
    // No hits: a phone's link, a Mac's push button under the note.
    let OcClearSearchRow = if desk {
        View{
            width: Fill height: 36 flow: Right align: Align{y: 0.5} padding: Inset{left: 8}
            View{
                width: 104 height: 28 flow: Overlay align: Align{x: 0.5 y: 0.5}
                RoundedView{width: Fill height: Fill draw_bg +: {color: mac_button border_radius: 3.0 border_size: 1.0 border_color: mac_border}}
                sb_c_text := OcLabel{text: "Clear search"}
                sb_c_hit := OcHit{draw_bg.border_radius: 3.0}
            }
        }
    } else {
        View{
            width: Fill height: 30 flow: Overlay
            View{
                width: Fill height: Fill align: Align{y: 0.5} padding: Inset{left: 28}
                sb_c_text := OcLabel{text: "Clear search" draw_text +: {color: #(crate::chrome::ink("link")) text_style +: {font_size: 9.75}}}
            }
            sb_c_hit := OcRowHit{}
        }
    }

    mod.widgets.OcSidebarBody = View{
        width: Fill height: Fill flow: Down spacing: 0

        // New chat (pencil + label), the web's `newSession` row.
        sb_new_chat := View{
            width: Fill height: by(34, 28) flow: Overlay
            View{
                width: Fill height: Fill flow: Right spacing: by(10, 7) align: Align{y: 0.5}
                padding: Inset{left: 8}
                Svg{
                    width: 16 height: 16 animating: false
                    draw_svg.svg: file_resource(#(crate::chrome::icon("pencil")))
                    draw_svg.preserve_viewbox: true
                    draw_svg.color: by(svg_own, mac_link)
                }
                OcLabel{text: "New chat"}
            }
            sb_new_chat_hit := OcRowHit{}
        }

        // Search chats: the field, its magnifier and the clear button.
        sb_search_box := View{
            width: Fill height: by(34, 28) flow: Overlay margin: Inset{top: by(8, 6)}
            sb_search := TextInput{
                width: Fill height: Fill text: ""
                empty_text: "Search chats"
                padding: Inset{left: by(32, 26) right: by(30, 26) top: by(9, 6) bottom: by(7, 6)}
                margin: 0
                draw_bg.color: theme.color_bg_app
                draw_bg.color_hover: theme.color_bg_app
                draw_bg.color_focus: theme.color_bg_app
                draw_bg.color_down: theme.color_bg_app
                draw_bg.color_empty: theme.color_bg_app
                draw_bg.color_disabled: theme.color_bg_app
                draw_bg.border_radius: by(4.0, 3.0)
                draw_bg.border_size: 1.0
                draw_bg.border_color: theme.color_outset_1
                draw_bg.border_color_2: theme.color_outset_1
                draw_bg.border_color_2_hover: theme.color_outset_1
                draw_bg.border_color_2_focus: by(#2F6FEB, mac_primary)
                draw_bg.border_color_2_down: theme.color_outset_1
                draw_bg.border_color_2_empty: theme.color_outset_1
                draw_bg.border_color_2_disabled: theme.color_outset_1
                draw_bg.border_color_hover: theme.color_outset_1
                draw_bg.border_color_focus: by(#2F6FEB, mac_primary)
                draw_bg.border_color_down: theme.color_outset_1
                draw_bg.border_color_empty: theme.color_outset_1
                draw_bg.border_color_disabled: theme.color_outset_1
                draw_text.color: theme.color_fg_app
                draw_text.color_hover: theme.color_fg_app
                draw_text.color_focus: theme.color_fg_app
                draw_text.color_down: theme.color_fg_app
                // A18: the placeholder is the secondary ink (the web's
                // `.searchInput::placeholder` is the tertiary label, one
                // level with it); #8E8E93 read 3.26:1 on the field.
                draw_text.color_empty: by(phone_muted, mac_placeholder)
                draw_text.color_empty_hover: by(phone_muted, mac_placeholder)
                draw_text.color_empty_focus: by(phone_muted, mac_placeholder)
                draw_text.color_disabled: #8E8E93
                draw_text.text_style: TextStyle{font_family: OcFace400 font_size: by(10.5, 9.75) line_spacing: 1.2}
                draw_cursor.color: by(#2F6FEB, mac_primary)
            }
            View{
                width: by(32, 26) height: Fill align: Align{x: 0.5 y: 0.5}
                Svg{
                    width: by(15, 13) height: by(15, 13) animating: false
                    draw_svg.svg: file_resource(#(crate::chrome::icon("search")))
                    draw_svg.preserve_viewbox: true
                }
            }
            sb_search_clear_row := View{
                width: Fill height: Fill align: Align{x: 1.0 y: 0.5} padding: Inset{right: 3}
                visible: false
                View{
                    width: by(28, 22) height: by(28, 22) flow: Overlay align: Align{x: 0.5 y: 0.5}
                    Svg{
                        width: 12 height: 12 animating: false
                        draw_svg.svg: file_resource(#(crate::chrome::icon("x")))
                        draw_svg.preserve_viewbox: true
                    }
                    sb_search_clear := OcHit{draw_bg.border_radius: by(14.0, 3.0)}
                }
            }
        }

        // By workspace | All, and the sort control on the right.
        sb_modes := View{
            // 32 tall: the segments (track minus its 2 px inset) are 28.
            width: Fill height: by(32, 28) flow: Overlay margin: Inset{top: by(12, 6) bottom: by(8, 4)}
            RoundedView{
                width: Fit height: Fill flow: Right padding: 2
                draw_bg +: {color: by(phone_selected, mac_selected) border_radius: by(9.0, 3.5)}
                sb_seg_ws := OcSegment{width: by(118, 94)}
                sb_seg_all := OcSegment{width: by(64, 34)}
            }
            View{
                width: Fill height: Fill align: Align{x: 1.0 y: 0.5}
                View{
                    width: Fit height: Fill flow: Overlay align: Align{x: 0.5 y: 0.5}
                    View{
                        width: Fit height: Fill flow: Right spacing: 4 align: Align{y: 0.5}
                        padding: Inset{left: by(8, 4) right: by(6, 2)}
                        sb_sort_label := OcLabel{text: "Recent" draw_text +: {text_style +: {font_size: by(9.75, 9.0)}}}
                        Svg{
                            width: by(12, 10) height: by(12, 10) animating: false
                            draw_svg.svg: file_resource(#(crate::chrome::icon("chev_down")))
                            draw_svg.preserve_viewbox: true
                        }
                    }
                    sb_sort := OcHit{}
                }
            }
        }

        // Under the sort row, in the list's own place: the row has no room to spare.
        sb_list_spinner := OcListSpinner{}

        // The tree: one PortalList, one template per row kind. The rows are
        // native labels bound to the store's sessions (never measured text).
        thread_list := PortalList{
            width: Fill height: Fill flow: Down drag_scrolling: true

            SbGroupTpl := View{
                width: Fill height: by(36, 28) flow: Overlay
                View{
                    width: Fill height: Fill flow: Right spacing: by(6, 4) align: Align{y: 0.5}
                    padding: Inset{left: by(6, 4) right: 4}
                    View{
                        width: 16 height: 16 flow: Overlay align: Align{x: 0.5 y: 0.5}
                        sb_g_open := View{
                            width: 14 height: 14
                            Svg{
                                width: 14 height: 14 animating: false
                                draw_svg.svg: file_resource(#(crate::chrome::icon("chev_down")))
                                draw_svg.preserve_viewbox: true
                            }
                        }
                        sb_g_closed := View{
                            width: 14 height: 14 visible: false
                            Svg{
                                width: 14 height: 14 animating: false
                                draw_svg.svg: file_resource(#(crate::chrome::icon("chev_right")))
                                draw_svg.preserve_viewbox: true
                            }
                        }
                    }
                    sb_g_label := OcMedium{
                        width: Fill text: ""
                        max_lines: 1 text_overflow: TextOverflow.Ellipsis
                        draw_text +: {color: by(theme.color_fg_app, mac_muted) text_style +: {font_family: by(OcFace500, OcFace600) font_size: by(11.25, 8.25)}}
                    }
                    sb_g_count := RoundedView{
                        width: Fit height: by(20, 16) align: Align{x: 0.5 y: 0.5} visible: false
                        padding: Inset{left: by(8, 5) right: by(8, 5)}
                        draw_bg +: {color: by(theme.color_bg_even, mac_selected) border_radius: by(10.0, 4.0)}
                        sb_g_count_label := OcMuted{text: "" draw_text +: {text_style +: {font_size: by(9.0, 8.25)}}}
                    }
                    View{
                        width: by(32, 24) height: by(28, 24) flow: Overlay align: Align{x: 0.5 y: 0.5}
                        sb_g_more_on := RoundedView{
                            width: Fill height: Fill visible: false
                            draw_bg +: {color: by(theme.color_bg_even, mac_selected) border_radius: by(14.0, 3.0)}
                        }
                        Svg{
                            width: 16 height: 16 animating: false
                            draw_svg.svg: file_resource(#(crate::chrome::icon("more_muted")))
                            draw_svg.preserve_viewbox: true
                        }
                    }
                }
                sb_g_hit := OcRowHit{}
                // The "⋯" hit sits ABOVE the row's hit (later siblings take
                // the press first), so it opens the menu, not the toggle.
                View{
                    width: Fill height: Fill align: Align{x: 1.0 y: 0.5} padding: Inset{right: by(4, 2)}
                    sb_g_more := OcHit{width: by(32, 28) height: 28 draw_bg.border_radius: by(14.0, 3.0)}
                }
            }

            SbRowTpl := View{
                width: Fill height: by(32, 28) flow: Overlay
                sb_r_sel := RoundedView{
                    width: Fill height: Fill visible: false
                    draw_bg +: {color: by(phone_selected, mac_selected) border_radius: by(8.0, 3.0)}
                }
                sb_r_focus := RoundedView{
                    width: Fill height: Fill visible: false
                    draw_bg +: {color: #00000000 border_radius: by(8.0, 3.0) border_size: 1.5 border_color: by(#2F6FEB, mac_primary)}
                }
                sb_r_body := View{
                    width: Fill height: Fill flow: Right spacing: by(6, 6) align: Align{y: 0.5}
                    padding: Inset{left: by(6, 4) right: 8}
                    View{
                        width: 16 height: 16 flow: Overlay align: Align{x: 0.5 y: 0.5}
                        sb_st_run := View{
                            width: 16 height: 16 flow: Overlay align: Align{x: 0.5 y: 0.5} visible: false
                            RoundedView{width: 13 height: 13 draw_bg +: {color: #2F6FEB2E border_radius: 6.5}}
                            RoundedView{width: 7 height: 7 draw_bg +: {color: #2F6FEB border_radius: 3.5}}
                        }
                        sb_st_wait := RoundedView{width: 7 height: 7 visible: false draw_bg +: {color: #F5A524 border_radius: 3.5}}
                        sb_st_fail := RoundedView{width: 7 height: 7 visible: false draw_bg +: {color: #D93025 border_radius: 3.5}}
                        sb_st_done := View{
                            width: 13 height: 13 visible: false
                            Svg{
                                width: 13 height: 13 animating: false
                                draw_svg.svg: file_resource(#(crate::chrome::icon("check")))
                                draw_svg.preserve_viewbox: true
                            }
                        }
                        sb_st_idle := RoundedView{width: 9 height: 9 visible: false draw_bg +: {color: #00000000 border_radius: 4.5 border_size: 1.2 border_color: #AEAEB2}}
                    }
                    sb_r_title := OcLabel{
                        width: Fill text: ""
                        max_lines: 1 text_overflow: TextOverflow.Ellipsis
                    }
                    sb_r_hl := View{
                        width: Fill height: Fit flow: Right align: Align{y: 0.5} visible: false
                        sb_r_pre := OcLabel{text: ""}
                        RoundedView{
                            width: Fit height: Fit padding: Inset{left: 2 right: 2 top: 1 bottom: 1}
                            draw_bg +: {color: #FCE8B2 border_radius: by(4.0, 2.0)}
                            sb_r_hit := OcMatchHit{text: ""}
                        }
                        sb_r_post := OcMatchTail{text: ""}
                    }
                    // A29 — a Session holding a /btw aside while another is
                    // on screen: a small "/btw" chip (blue dot answering,
                    // red dot failed / stale), the operator's 2026-10-02 ask.
                    sb_r_aside := RoundedView{
                        width: Fit height: by(18, 16) visible: false
                        flow: Right spacing: 4 align: Align{y: 0.5}
                        padding: Inset{left: by(6, 5) right: by(7, 5)}
                        draw_bg +: {color: by(theme.color_bg_even, mac_selected) border_radius: by(9.0, 3.0)}
                        sb_r_aside_run := RoundedView{width: 6 height: 6 visible: false draw_bg +: {color: #2F6FEB border_radius: 3.0}}
                        sb_r_aside_fail := RoundedView{width: 6 height: 6 visible: false draw_bg +: {color: #D93025 border_radius: 3.0}}
                        sb_r_aside_label := OcMuted{text: "" draw_text +: {text_style +: {font_size: 8.25}}}
                    }
                    sb_r_time := OcMuted{text: "" draw_text +: {color: by(phone_muted, theme.color_text_muted) text_style +: {font_size: by(9.0, 9.0)}}}
                    // #18 — room for the delete × laid over the row below.
                    sb_r_del_room := View{width: 18 height: 1 visible: false}
                }
                // The row's context menu by touch: a long press anywhere on
                // it (a right-click is read from the press itself:
                // `secondary_press`). It shares the press with the hits above
                // (`capture_overload`), which act on the primary button only,
                // and never takes the keyboard: a press in the row's rename
                // field leaves the keys in the field.
                sb_r_ctx := View{width: Fill height: Fill cursor: by(MouseCursor.Hand, MouseCursor.Default) capture_overload: true grab_key_focus: false}
                sb_r_open := OcRowHit{}
                // #18 — the delete ×, ABOVE the row's open hit (later siblings
                // take the press first); never on the open chat.
                sb_r_del := View{
                    width: Fill height: Fill align: Align{x: 1.0 y: 0.5} padding: Inset{right: 4} visible: false
                    View{
                        width: 24 height: 24 flow: Overlay align: Align{x: 0.5 y: 0.5}
                        Svg{
                            width: 10 height: 10 animating: false
                            draw_svg.svg: file_resource(#(crate::chrome::icon("x")))
                            draw_svg.preserve_viewbox: true
                        }
                        sb_r_del_hit := OcHit{draw_bg.border_radius: 12.0}
                    }
                }
                // #18 — the explicit confirmation in place of the row (and
                // "Deleting…" while it runs); the title stays so the chat
                // being deleted is never in doubt. Its left inset is the
                // body's 6 + the 16 px status box + 6 (a Mac's body 4), so the
                // title stays put.
                sb_r_ask := View{
                    width: Fill height: Fill flow: Right spacing: 4 align: Align{y: 0.5}
                    padding: Inset{left: by(28, 26) right: 4} visible: false
                    sb_r_ask_title := OcMuted{
                        width: Fill text: ""
                        max_lines: 1 text_overflow: TextOverflow.Ellipsis
                    }
                    sb_r_ask_q := OcMedium{text: "Delete?" draw_text +: {text_style +: {font_size: 9.75}}}
                    sb_r_ask_no_box := View{
                        width: 56 height: 28 flow: Overlay align: Align{x: 0.5 y: 0.5}
                        sb_r_ask_no_label := OcLabel{text: "Cancel" draw_text +: {color: #(crate::chrome::ink("link")) text_style +: {font_size: 9.75}}}
                        sb_r_ask_no := OcHit{}
                    }
                    sb_r_ask_yes_box := View{
                        width: 52 height: 28 flow: Overlay align: Align{x: 0.5 y: 0.5}
                        sb_r_ask_yes_label := OcMedium{text: "Delete" draw_text +: {color: #(crate::chrome::ink("danger")) text_style +: {font_size: 9.75}}}
                        sb_r_ask_yes := OcHit{}
                    }
                    sb_r_ask_busy := OcMuted{text: "Deleting…" draw_text +: {text_style +: {font_size: 9.0}}}
                }
                // Rename: the title becomes a field in place (Return saves;
                // Escape or a click elsewhere keeps the title). Its text
                // starts where the title does (28 = the body's 6 + 16 + 6; a
                // Mac's 26 = 4 + 16 + 6, less the Mac field's 4).
                sb_r_rename := View{
                    width: Fill height: Fill align: Align{y: 0.5}
                    padding: Inset{left: by(21, 22) right: 4} visible: false
                    sb_r_rename_input := TextInput{
                        width: Fill height: by(26, 22) text: ""
                        padding: Inset{left: by(7, 4) right: by(7, 4) top: by(5, 4) bottom: 3} margin: 0
                        draw_bg.color: by(theme.color_bg_app, mac_field)
                        draw_bg.color_hover: by(theme.color_bg_app, mac_field)
                        draw_bg.color_focus: by(theme.color_bg_app, mac_field)
                        draw_bg.color_down: by(theme.color_bg_app, mac_field)
                        draw_bg.color_empty: by(theme.color_bg_app, mac_field)
                        draw_bg.color_disabled: by(theme.color_bg_app, mac_field)
                        draw_bg.border_radius: by(6.0, 2.0)
                        draw_bg.border_size: 1.0
                        draw_bg.border_color: by(#2F6FEB, mac_border)
                        draw_bg.border_color_2: by(#2F6FEB, mac_border)
                        draw_bg.border_color_2_hover: by(#2F6FEB, mac_border)
                        draw_bg.border_color_2_focus: by(#2F6FEB, mac_primary)
                        draw_bg.border_color_2_down: by(#2F6FEB, mac_border)
                        draw_bg.border_color_2_empty: by(#2F6FEB, mac_border)
                        draw_bg.border_color_2_disabled: by(theme.color_outset_1, mac_border)
                        draw_bg.border_color_hover: by(#2F6FEB, mac_border)
                        draw_bg.border_color_focus: by(#2F6FEB, mac_primary)
                        draw_bg.border_color_down: by(#2F6FEB, mac_border)
                        draw_bg.border_color_empty: by(#2F6FEB, mac_border)
                        draw_bg.border_color_disabled: by(theme.color_outset_1, mac_border)
                        draw_text.color: theme.color_fg_app
                        draw_text.color_hover: theme.color_fg_app
                        draw_text.color_focus: theme.color_fg_app
                        draw_text.color_down: theme.color_fg_app
                        draw_text.color_empty: by(theme.color_text_muted, mac_placeholder)
                        draw_text.color_empty_hover: by(theme.color_text_muted, mac_placeholder)
                        draw_text.color_empty_focus: by(theme.color_text_muted, mac_placeholder)
                        draw_text.color_disabled: by(#8E8E93, mac_muted)
                        draw_text.text_style: TextStyle{font_family: OcFace400 font_size: by(10.5, 9.75) line_spacing: 1.2}
                        draw_cursor.color: by(#2F6FEB, mac_primary)
                    }
                }
            }

            SbNoteTpl := View{
                width: Fill height: Fit padding: Inset{left: 28 right: 8 top: 7 bottom: 7}
                sb_n_text := OcMuted{width: Fill text: ""}
            }

            SbClearTpl := OcClearSearchRow{}

            SbDividerTpl := View{
                width: Fill height: 13 align: Align{y: 0.5} padding: Inset{left: 4 right: 4}
                OcRule{}
            }
        }
    }

    // The web's collapsed rail (`.collapsed`, 56 px): expand, New chat,
    // Search (expands + focuses the field), Add workspace — icon buttons
    // with 36 px hit targets.
    let OcRailButton = View{
        width: by(36, 28) height: by(36, 28) flow: Overlay align: Align{x: 0.5 y: 0.5}
        rb_icon := Svg{
            width: by(18, 16) height: by(18, 16) animating: false
            draw_svg.svg: file_resource(#(crate::chrome::icon("pencil")))
            draw_svg.preserve_viewbox: true
            draw_svg.color: by(svg_own, mac_link)
        }
        rb_hit := OcHit{draw_bg.border_radius: by(10.0, 3.0)}
    }
    mod.widgets.OcSidebarRail = View{
        width: Fill height: Fill flow: Down spacing: by(12, 4) align: Align{x: 0.5}
        // The window's lights hold the rail's top on a window with no title bar.
        padding: Inset{top: #(crate::desk::by(6.0, if crate::desk::unified() { 60.0 } else { 6.0 }))}
        rail_expand := OcRailButton{rb_icon +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("panel")))}}}
        rail_new_chat := OcRailButton{rb_icon +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("pencil")))}}}
        rail_search := OcRailButton{rb_icon +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("search")))}}}
        rail_add := OcRailButton{rb_icon +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("plus")))}}}
    }

    // The sidebar footer: + Add workspace.
    mod.widgets.OcSidebarFoot = View{
        width: Fill height: Fit flow: Down
        sb_add := View{
            width: Fill height: by(34, 28) flow: Overlay
            View{
                width: Fill height: Fill flow: Right spacing: by(10, 7) align: Align{y: 0.5}
                padding: Inset{left: 8}
                Svg{
                    width: by(15, 16) height: by(15, 16) animating: false
                    draw_svg.svg: file_resource(#(crate::chrome::icon("plus")))
                    draw_svg.preserve_viewbox: true
                    draw_svg.color: by(svg_own, mac_link)
                }
                OcLabel{text: "Add workspace"}
            }
            sb_add_hit := OcRowHit{}
        }
    }

    // A26 — the web's sidebar footer entries after Fleet
    // (ProductSidebar.tsx:984-1016): the theme toggle (its icon and label
    // follow System / Light / Dark; a click cycles them, use-theme.ts:44-49)
    // and Settings. The operator chose the web's placement (parity row
    // shell/g-settings). Same row metrics as + Add workspace and Fleet
    // (34 px, a 15 px icon, a 10 px gap, the row label); the collapsed rail
    // keeps the icons only, centred like the rail's buttons
    // (`.collapsed .settings`, ProductSidebar.module.css:880-884).
    mod.widgets.OcSidebarFootNav = View{
        width: Fill height: Fit flow: Down
        sb_theme := View{
            width: Fill height: by(34, 28) flow: Overlay
            sb_theme_row := View{
                width: Fill height: Fill flow: Right spacing: by(10, 7) align: Align{y: 0.5}
                padding: Inset{left: 8}
                View{
                    width: by(15, 16) height: by(15, 16) flow: Overlay
                    sb_theme_ic_system := View{
                        width: by(15, 16) height: by(15, 16)
                        Svg{width: by(15, 16) height: by(15, 16) animating: false draw_svg.svg: file_resource(#(crate::chrome::icon("monitor"))) draw_svg.preserve_viewbox: true draw_svg.color: by(svg_own, mac_link)}
                    }
                    sb_theme_ic_light := View{
                        width: by(15, 16) height: by(15, 16) visible: false
                        Svg{width: by(15, 16) height: by(15, 16) animating: false draw_svg.svg: file_resource(#(crate::chrome::icon("sun"))) draw_svg.preserve_viewbox: true draw_svg.color: by(svg_own, mac_link)}
                    }
                    sb_theme_ic_dark := View{
                        width: by(15, 16) height: by(15, 16) visible: false
                        Svg{width: by(15, 16) height: by(15, 16) animating: false draw_svg.svg: file_resource(#(crate::chrome::icon("moon"))) draw_svg.preserve_viewbox: true draw_svg.color: by(svg_own, mac_link)}
                    }
                }
                View{width: Fill height: 1 visible: by(false, true)}
                sb_theme_label := OcLabel{text: "System" margin: Inset{right: by(0, 8)} draw_text +: {color: by(theme.color_fg_app, mac_muted)}}
            }
            sb_theme_hit := OcHit{draw_bg.color_hover: #00000000 draw_bg.color_2_hover: #00000000}
        }
        sb_settings := View{
            width: Fill height: by(34, 28) flow: Overlay
            sb_settings_row := View{
                width: Fill height: Fill flow: Right spacing: by(10, 7) align: Align{y: 0.5}
                padding: Inset{left: 8}
                Svg{width: by(15, 16) height: by(15, 16) animating: false draw_svg.svg: file_resource(#(crate::chrome::icon("gear"))) draw_svg.preserve_viewbox: true draw_svg.color: by(svg_own, mac_link)}
                sb_settings_label := OcLabel{text: "Settings"}
            }
            sb_settings_hit := OcHit{draw_bg.color_hover: #00000000 draw_bg.color_2_hover: #00000000}
        }
    }

    // A desktop's sort control is a pop-up: the chosen order checked at the
    // leading edge, the way every menu here marks it.
    mod.widgets.OcSortMenu = OcMenuPanel{
        width: 132 height: Fit flow: Down padding: by(4, 5) visible: false
        draw_bg +: {color: by(theme.color_bg_app, mac_menu) border_radius: by(10.0, 6.0) border_size: by(1.0, 0.65) border_color: by(theme.color_outset_1, mac_menu_edge)}
        View{
            width: Fill height: 24 flow: Overlay
            View{
                width: Fill height: Fill flow: Right spacing: 4 align: Align{y: 0.5} padding: Inset{left: 6}
                View{width: 14 height: 14 sb_sort_recent_on := View{width: 14 height: 14 visible: false Svg{width: 14 height: 14 animating: false draw_svg.svg: file_resource(#(crate::chrome::icon("check"))) draw_svg.preserve_viewbox: true}}}
                sb_sort_recent_word := OcLabel{text: "Recent"}
            }
            sb_sort_recent := OcHit{}
        }
        View{
            width: Fill height: 24 flow: Overlay
            View{
                width: Fill height: Fill flow: Right spacing: 4 align: Align{y: 0.5} padding: Inset{left: 6}
                View{width: 14 height: 14 sb_sort_oldest_on := View{width: 14 height: 14 visible: false Svg{width: 14 height: 14 animating: false draw_svg.svg: file_resource(#(crate::chrome::icon("check"))) draw_svg.preserve_viewbox: true}}}
                sb_sort_oldest_word := OcLabel{text: "Oldest"}
            }
            sb_sort_oldest := OcHit{}
        }
        View{
            width: Fill height: 24 flow: Overlay
            View{
                width: Fill height: Fill flow: Right spacing: 4 align: Align{y: 0.5} padding: Inset{left: 6}
                View{width: 14 height: 14 sb_sort_fixed_on := View{width: 14 height: 14 visible: false Svg{width: 14 height: 14 animating: false draw_svg.svg: file_resource(#(crate::chrome::icon("check"))) draw_svg.preserve_viewbox: true}}}
                sb_sort_fixed_word := OcLabel{text: "Fixed"}
            }
            sb_sort_fixed := OcHit{}
        }
    }

    // A phone renames a workspace on its menu's card; a Mac renames the row in
    // place (E7 6): its name becomes a field over itself (`sb_rename_place`, which
    // the host lays over the group's name). Return keeps the name, Escape leaves
    // it, a press elsewhere keeps what was typed.
    let OcRenameInMenu = if desk {
        View{width: 0 height: 0 visible: false}
    } else {
        View{
            width: Fill height: Fit
            sb_rename_form := View{
                width: Fill height: Fit flow: Down spacing: 8 padding: 8 visible: false
                OcMuted{text: "Rename workspace"}
                sb_rename_input := TextInput{
                    width: Fill height: by(32, 28) text: "" empty_text: "Workspace name"
                    padding: Inset{left: 8 right: 8 top: by(8, 6) bottom: 6} margin: 0
                    draw_bg.color: theme.color_bg_app
                    draw_bg.color_hover: theme.color_bg_app
                    draw_bg.color_focus: theme.color_bg_app
                    draw_bg.color_down: theme.color_bg_app
                    draw_bg.color_empty: theme.color_bg_app
                    draw_bg.color_disabled: theme.color_bg_app
                    draw_bg.border_radius: by(6.0, 3.0)
                    draw_bg.border_size: 1.0
                    draw_bg.border_color: theme.color_outset_1
                    draw_bg.border_color_2: theme.color_outset_1
                    draw_bg.border_color_2_hover: theme.color_outset_1
                    draw_bg.border_color_2_focus: by(#2F6FEB, mac_primary)
                    draw_bg.border_color_2_down: theme.color_outset_1
                    draw_bg.border_color_2_empty: theme.color_outset_1
                    draw_bg.border_color_2_disabled: theme.color_outset_1
                    draw_bg.border_color_hover: by(#C7C7CC, mac_border)
                    draw_bg.border_color_focus: by(#2F6FEB, mac_primary)
                    draw_bg.border_color_down: by(#C7C7CC, mac_border)
                    draw_bg.border_color_empty: theme.color_outset_1
                    draw_bg.border_color_disabled: theme.color_outset_1
                    draw_text.color: theme.color_fg_app
                    draw_text.color_hover: theme.color_fg_app
                    draw_text.color_focus: theme.color_fg_app
                    draw_text.color_down: theme.color_fg_app
                    draw_text.color_empty: by(theme.color_text_muted, mac_placeholder)
                    draw_text.color_empty_hover: by(theme.color_text_muted, mac_placeholder)
                    draw_text.color_empty_focus: by(theme.color_text_muted, mac_placeholder)
                    draw_text.color_disabled: #8E8E93
                    draw_text.text_style: TextStyle{font_family: OcFace400 font_size: by(10.5, 9.75) line_spacing: 1.2}
                    draw_cursor.color: by(#2F6FEB, mac_primary)
                }
                View{
                    width: Fill height: by(30, 28) flow: Right spacing: 8 align: Align{x: 1.0 y: 0.5}
                    View{
                        width: by(70, 64) height: 28 flow: Overlay align: Align{x: 0.5 y: 0.5}
                        RoundedView{width: Fill height: Fill draw_bg +: {color: by(theme.color_bg_app, mac_button) border_radius: by(7.0, 3.0) border_size: 1.0 border_color: theme.color_outset_1}}
                        OcLabel{text: "Cancel" draw_text +: {text_style +: {font_size: 9.75}}}
                        sb_rename_cancel := OcHit{draw_bg.border_radius: by(7.0, 3.0)}
                    }
                    View{
                        width: by(70, 64) height: 28 flow: Overlay align: Align{x: 0.5 y: 0.5}
                        RoundedView{width: Fill height: Fill draw_bg +: {color: by(#1D1D1F, mac_primary) border_radius: by(7.0, 3.0)}}
                        OcLabel{text: "Save" draw_text +: {color: #FFFFFF text_style +: {font_size: 9.75}}}
                        sb_rename_save := OcHit{draw_bg.border_radius: by(7.0, 3.0) draw_bg.color_hover: by(#00000000, #00000012) draw_bg.color_2_hover: by(#00000000, #00000012) draw_bg.color_down: by(#8080801F, #00000020) draw_bg.color_2_down: by(#8080801F, #00000020)}
                    }
                }
            }
        }
    }
    mod.widgets.OcRenameInPlace = if desk {
        View{
            width: Fill height: 22 flow: Overlay
            sb_rename_form := View{
                width: Fill height: Fill flow: Overlay visible: false
                sb_rename_input := TextInput{
                    width: Fill height: Fill text: "" empty_text: "Workspace name"
                    padding: Inset{left: 4 right: 4 top: 4 bottom: 3} margin: 0
                    draw_bg.color: mac_field
                    draw_bg.color_hover: mac_field
                    draw_bg.color_focus: mac_field
                    draw_bg.color_down: mac_field
                    draw_bg.color_empty: mac_field
                    draw_bg.color_disabled: mac_field
                    draw_bg.border_radius: 2.0
                    draw_bg.border_size: 1.0
                    draw_bg.border_color: mac_border
                    draw_bg.border_color_2: mac_border
                    draw_bg.border_color_2_hover: mac_border
                    draw_bg.border_color_2_focus: mac_primary
                    draw_bg.border_color_2_down: mac_border
                    draw_bg.border_color_2_empty: mac_border
                    draw_bg.border_color_2_disabled: mac_border
                    draw_bg.border_color_hover: mac_border
                    draw_bg.border_color_focus: mac_primary
                    draw_bg.border_color_down: mac_border
                    draw_bg.border_color_empty: mac_border
                    draw_bg.border_color_disabled: mac_border
                    draw_text.color: theme.color_fg_app
                    draw_text.color_hover: theme.color_fg_app
                    draw_text.color_focus: theme.color_fg_app
                    draw_text.color_down: theme.color_fg_app
                    draw_text.color_empty: mac_placeholder
                    draw_text.color_empty_hover: mac_placeholder
                    draw_text.color_empty_focus: mac_placeholder
                    draw_text.color_disabled: mac_muted
                    draw_text.text_style: TextStyle{font_family: OcFace600 font_size: 8.25 line_spacing: 1.2}
                    draw_cursor.color: mac_primary
                }
            }
        }
    } else {
        View{width: 0 height: 0 visible: false}
    }

    // The workspace overflow menu (board 4): New chat here / Rename / Remove
    // from sidebar, and the inline rename form. The host positions it next to
    // the clicked row's "⋯" (a margin inside a full-window overlay).
    mod.widgets.OcWorkspaceMenu = OcMenuPanel{
        width: 200 height: Fit flow: Down padding: by(4, 5)
        draw_bg +: {color: by(theme.color_bg_app, mac_menu) border_radius: by(10.0, 6.0) border_size: by(1.0, 0.65) border_color: by(theme.color_outset_1, mac_menu_edge)}
        sb_menu_items := View{
            width: Fill height: Fit flow: Down
            View{
                width: Fill height: by(34, 24) flow: Overlay
                View{width: Fill height: Fill align: Align{y: 0.5} padding: Inset{left: by(12, 8)} OcLabel{text: "New chat here"}}
                sb_menu_new := OcHit{}
            }
            View{
                width: Fill height: by(34, 24) flow: Overlay
                View{width: Fill height: Fill align: Align{y: 0.5} padding: Inset{left: by(12, 8)} OcLabel{text: "Rename"}}
                sb_menu_rename := OcHit{}
            }
            View{
                width: Fill height: by(34, 24) flow: Overlay
                View{width: Fill height: Fill align: Align{y: 0.5} padding: Inset{left: by(12, 8)} OcLabel{text: "Remove from sidebar"}}
                sb_menu_remove := OcHit{}
            }
        }
        OcRenameInMenu{}
    }

    // A chat row's context menu (a right-click or a long press on the row):
    // Rename, and Delete where the row offers it. The host positions it at
    // the press, in the same full-window layer as the workspace menu. A Mac's
    // is the workspace menu's material, its rows in the menu's own ink.
    mod.widgets.OcChatMenu = OcMenuPanel{
        width: 168 height: Fit flow: Down padding: by(4, 5)
        draw_bg +: {color: by(theme.color_bg_app, mac_menu) border_radius: by(10.0, 6.0) border_size: by(1.0, 0.65) border_color: by(theme.color_outset_1, mac_menu_edge)}
        sb_chat_rename_row := View{
            width: Fill height: by(34, 24) flow: Overlay
            View{width: Fill height: Fill align: Align{y: 0.5} padding: Inset{left: by(12, 8)} OcLabel{text: "Rename"}}
            sb_chat_rename := OcHit{}
        }
        sb_chat_delete_row := View{
            width: Fill height: by(34, 24) flow: Overlay
            View{width: Fill height: Fill align: Align{y: 0.5} padding: Inset{left: by(12, 8)} OcLabel{text: "Delete" draw_text +: {color: by(#(crate::chrome::ink("danger")), theme.color_fg_app)}}}
            sb_chat_delete := OcHit{}
        }
    }

    // ============================================================ HEADER
    // A desktop's parts with no phone twin: the toolbar's fill, the segmented
    // "Chat | Trajectory" track and its raised segment (host.rs moves the face).
    let OcBarBase = if desk { SolidView{draw_bg +: {color: mac_bar}} } else { View{} }
    let OcTabsBase = if desk { RoundedView{draw_bg +: {color: mac_selected border_radius: 3.5}} } else { View{} }
    let OcTabFace = if desk { RoundedView{draw_bg +: {color: #00000000 border_radius: 2.5 border_size: 1.0 border_color: #00000000}} } else { View{} }
    // The conversation header (the web's `.conversation-header`, 52 px): the
    // compact menu trigger, the session title + workspace path, and the Review
    // / Settings actions — they live HERE, where they have room (the old
    // sidebar header truncated "Settings" to "Setti…" inside 260 px).
    mod.widgets.OcHeaderBar = View{
        width: Fill height: Fit flow: Down
        hd_bar := OcBarBase{
            width: Fill height: by(52, mac_bar_h) flow: Overlay
            hd_left := View{
                width: Fill height: Fill flow: Right spacing: by(6, 8) align: Align{y: 0.5}
                padding: Inset{left: 16 right: 200}
                // A desktop's collapsed sidebar: the way back, by the lights.
                hd_expand := View{
                    width: 28 height: 28 flow: Overlay align: Align{x: 0.5 y: 0.5} visible: false
                    Svg{
                        width: 16 height: 16 animating: false
                        draw_svg.svg: file_resource(#(crate::chrome::icon("panel_muted")))
                        draw_svg.preserve_viewbox: true
                    }
                    hd_expand_hit := OcHit{draw_bg.border_radius: 3.0}
                }
                hd_menu := View{
                    width: by(36, 28) height: by(36, 28) flow: Overlay align: Align{x: 0.5 y: 0.5} visible: false
                    Svg{
                        width: by(20, 16) height: by(20, 16) animating: false
                        draw_svg.svg: file_resource(#(crate::chrome::icon("menu")))
                        draw_svg.preserve_viewbox: true
                    }
                    sidebar_toggle_hit := OcHit{draw_bg.border_radius: by(8.0, 3.0)}
                }
                View{
                    width: Fill height: Fit flow: Down spacing: by(1, 0)
                    hd_title := OcMedium{
                        width: Fill text: ""
                        max_lines: 1 text_overflow: TextOverflow.Ellipsis
                        draw_text +: {text_style +: {font_family: by(OcFace500, OcFace600) font_size: by(9.75, 11.25)}}
                    }
                    hd_path := OcMuted{
                        width: Fill text: ""
                        max_lines: 1 text_overflow: TextOverflow.Ellipsis
                        draw_text +: {text_style +: {font_size: by(8.25, 9.0)}}
                    }
                }
                // A6 — the web's "Chat | Trajectory" session views
                // (`App.tsx:2377-2403`, `.conversationTabs`): shown only while
                // the server advertises a supervision surface; the current
                // view is ink with a 2 px blue underline, the other muted.
                hd_tabs := OcTabsBase{
                    width: Fit height: by(Fill, 28) flow: Right spacing: 2 visible: false padding: by(0, 2)
                    hd_tab_chat := View{
                        width: Fit height: Fill flow: Overlay
                        hd_tab_chat_pad := OcTabFace{
                            width: Fit height: Fill flow: Right align: Align{y: 0.5}
                            padding: Inset{left: 10 right: 10}
                            hd_tab_chat_on := OcLabel{text: "Chat" draw_text +: {text_style +: {font_size: by(9.75, 9.0)}}}
                            hd_tab_chat_off := OcMuted{text: "Chat" visible: false draw_text +: {color: by(theme.color_text_muted, mac_ink) text_style +: {font_size: 9.75}}}
                        }
                        hd_tab_chat_barpad := View{
                            width: Fill height: Fill flow: Down align: Align{y: 1.0} visible: by(true, false)
                            padding: Inset{left: 9 right: 9}
                            hd_tab_chat_bar := RoundedView{width: Fill height: 2 draw_bg +: {color: #2F6FEB border_radius: 1.0}}
                        }
                        hd_tab_chat_hit := OcHitQuiet{draw_bg.border_radius: by(6.0, 2.5) draw_bg.color_down: by(#8080801F, #00000000) draw_bg.color_2_down: by(#8080801F, #00000000)}
                        // While a lost connection re-dials (`sync_surfaces`).
                        hd_tab_chat_veil := OcToolbarVeil{}
                    }
                    hd_tab_traj := View{
                        width: Fit height: Fill flow: Overlay
                        hd_tab_traj_pad := OcTabFace{
                            width: Fit height: Fill flow: Right align: Align{y: 0.5}
                            padding: Inset{left: 10 right: 10}
                            hd_tab_traj_on := OcLabel{text: "Trajectory" visible: false draw_text +: {text_style +: {font_size: by(9.75, 9.0)}}}
                            hd_tab_traj_off := OcMuted{text: "Trajectory" draw_text +: {color: by(theme.color_text_muted, mac_ink) text_style +: {font_size: 9.75}}}
                        }
                        hd_tab_traj_barpad := View{
                            width: Fill height: Fill flow: Down align: Align{y: 1.0} visible: by(true, false)
                            padding: Inset{left: 9 right: 9}
                            hd_tab_traj_bar := RoundedView{width: Fill height: 2 visible: false draw_bg +: {color: #2F6FEB border_radius: 1.0}}
                        }
                        hd_tab_traj_hit := OcHitQuiet{draw_bg.border_radius: by(6.0, 2.5) draw_bg.color_down: by(#8080801F, #00000000) draw_bg.color_2_down: by(#8080801F, #00000000)}
                        hd_tab_traj_veil := OcToolbarVeil{}
                    }
                }
            }
            hd_actions := View{
                width: Fill height: Fill flow: Right spacing: by(8, 2) align: Align{x: 1.0 y: 0.5}
                padding: Inset{right: by(16, 10)}
                // A8: the web's header "Copy as Markdown"
                // (CopyConversationButton.tsx; desktop only).
                hd_copy := View{
                    width: Fit height: by(30, 28) flow: Overlay visible: false
                    RoundedView{
                        width: Fit height: Fill flow: Right spacing: by(6, 5) align: Align{y: 0.5}
                        padding: Inset{left: by(10, 8) right: by(12, 8)}
                        draw_bg +: {color: by(theme.color_bg_app, #00000000) border_radius: by(9.0, 3.0) border_size: by(1.0, 0.0) border_color: theme.color_outset_1}
                        Svg{
                            width: by(14, 16) height: by(14, 16) animating: false
                            draw_svg.svg: file_resource(#(crate::chrome::icon("copy")))
                            draw_svg.preserve_viewbox: true
                        }
                        hd_copy_label := OcLabel{text: "Copy as Markdown" width: by(Fit, 136) draw_text +: {text_style +: {font_size: 9.75}}}
                    }
                    copy_open_hit := OcHit{draw_bg.border_radius: by(9.0, 3.0)}
                    hd_copy_veil := OcToolbarVeil{}
                }
                hd_review := View{
                    width: Fit height: by(30, 28) flow: Overlay
                    // The pill IS the sized container (a Fill background laid
                    // out before a Fit overlay's size is known resolves to 0x0).
                    RoundedView{
                        width: Fit height: Fill flow: Right spacing: by(6, 5) align: Align{y: 0.5}
                        padding: Inset{left: by(10, 8) right: by(12, 8)}
                        draw_bg +: {color: by(theme.color_bg_app, #00000000) border_radius: by(9.0, 3.0) border_size: by(1.0, 0.0) border_color: theme.color_outset_1}
                        Svg{
                            width: by(14, 16) height: by(14, 16) animating: false
                            draw_svg.svg: file_resource(#(crate::chrome::icon("diff")))
                            draw_svg.preserve_viewbox: true
                        }
                        hd_review_label := OcLabel{text: "Changes" draw_text +: {text_style +: {font_size: 9.75}}}
                    }
                    review_open_hit := OcHit{draw_bg.border_radius: by(9.0, 3.0)}
                    hd_review_veil := OcToolbarVeil{}
                }
                hd_settings := View{
                    width: Fit height: by(30, 28) flow: Overlay
                    // The pill IS the sized container (a Fill background laid
                    // out before a Fit overlay's size is known resolves to 0x0).
                    RoundedView{
                        width: Fit height: Fill flow: Right spacing: by(6, 5) align: Align{y: 0.5}
                        padding: Inset{left: by(10, 8) right: by(12, 8)}
                        draw_bg +: {color: by(theme.color_bg_app, #00000000) border_radius: by(9.0, 3.0) border_size: by(1.0, 0.0) border_color: theme.color_outset_1}
                        Svg{
                            width: by(14, 16) height: by(14, 16) animating: false
                            draw_svg.svg: file_resource(#(crate::chrome::icon("gear")))
                            draw_svg.preserve_viewbox: true
                        }
                        hd_settings_label := OcLabel{text: "Settings" draw_text +: {text_style +: {font_size: 9.75}}}
                    }
                    settings_open_hit := OcHit{draw_bg.border_radius: by(9.0, 3.0)}
                }
            }
        }
        OcRule{}

        // Board 12: the session is driven by another client. Full-width,
        // neutral, an info icon, the copy and a black "Take over" pill. A
        // Right flow with FIXED side slots: a Fill sibling resolves against
        // fixed siblings, never against Fit ones (#40b).
        hd_held := RoundedView{
            width: Fill height: Fit flow: Down visible: false
            draw_bg +: {color: theme.color_bg_odd border_radius: 1.0}
            View{
                width: Fill height: Fit flow: Right spacing: 12 align: Align{y: 0.5}
                padding: Inset{left: 16 right: 12 top: by(12, 6) bottom: by(12, 6)}
                Svg{
                    width: by(22, 16) height: by(22, 16) animating: false
                    draw_svg.svg: file_resource(#(crate::chrome::icon("info")))
                    draw_svg.preserve_viewbox: true
                }
                hd_held_text := OcLabel{
                    width: Fill text: "This session is open in another client. You can read along; take over to send."
                    draw_text +: {text_style +: {font_size: 9.75 line_spacing: 1.35}}
                }
                View{
                    width: by(100, 84) height: by(36, 28) flow: Overlay align: Align{x: 0.5 y: 0.5}
                    RoundedView{width: Fill height: Fill draw_bg +: {color: by(#000000, mac_primary) border_radius: by(18.0, 3.0)}}
                    OcMedium{text: "Take over" draw_text +: {color: #FFFFFF text_style +: {font_size: by(10.5, 9.75)}}}
                    hd_take_over := OcHit{draw_bg.border_radius: by(18.0, 3.0) draw_bg.color_hover: by(#00000000, #00000012) draw_bg.color_2_hover: by(#00000000, #00000012) draw_bg.color_down: by(#8080801F, #00000020) draw_bg.color_2_down: by(#8080801F, #00000020)}
                }
            }
            OcRule{}
        }

        // Board 10: the new-chat defaults strip, above an EMPTY conversation.
        hd_defaults := View{
            width: Fill height: Fit flow: Down visible: false
            View{
                width: Fill height: Fit flow: Right spacing: 8 align: Align{y: 0.5}
                padding: Inset{left: by(16, 20) right: by(8, 12) top: by(8, 4) bottom: by(8, 4)}
                // A13 (judge: the strip wrapped to 3 lines on a 360 px
                // phone): ONE line at every width, ellipsized; the full
                // defaults are one tap away (Change -> Settings).
                hd_defaults_text := OcLabel{
                    width: Fill text: "New chat defaults"
                    max_lines: 1 text_overflow: TextOverflow.Ellipsis
                    draw_text +: {color: by(theme.color_fg_app, mac_muted) text_style +: {font_size: by(9.75, 9.0) line_spacing: 1.45}}
                }
                View{
                    width: by(72, 60) height: by(30, 24) flow: Overlay align: Align{x: by(0.5, 1.0) y: 0.5}
                    OcLabel{text: "Change" draw_text +: {color: by(#(crate::chrome::ink("link")), mac_link) text_style +: {font_size: 9.75}}}
                    hd_defaults_change := OcHit{}
                }
            }
            OcRule{}
        }
    }

    // ========================================================== SETTINGS
    // One nav cell (desktop): icon + label, 40 px, an active fill layer.
    let OcNavCell = View{
        width: Fill height: by(40, 28) flow: Overlay
        nv_on := RoundedView{width: Fill height: Fill visible: false draw_bg +: {color: by(theme.color_bg_even, mac_selected) border_radius: by(10.0, 3.0)}}
        nv_row := View{
            width: Fill height: Fill flow: Right spacing: by(10, 7) align: Align{y: 0.5} padding: Inset{left: by(12, 8)}
            nv_icon := Svg{
                width: by(17, 16) height: by(17, 16) animating: false
                draw_svg.svg: file_resource(#(crate::chrome::icon("gear")))
                draw_svg.preserve_viewbox: true
                draw_svg.color: by(svg_own, mac_link)
            }
            nv_label := OcLabel{text: ""}
        }
        nv_hit := OcRowHit{draw_bg.border_radius: by(10.0, 3.0)}
    }
    // One rail cell (phone): the icon in a 40 px chip; the selected cell
    // shows the accent icon on a blue-tinted chip (board 6).
    let OcRailCell = View{
        width: 40 height: 40 flow: Overlay align: Align{x: 0.5 y: 0.5}
        // A26: the chip and the selected icon follow the look (light keeps
        // board 6's #EEF3FE and #2F6FEB).
        rl_on := RoundedView{width: Fill height: Fill visible: false draw_bg +: {color: #(crate::chrome::ink("accent_tint")) border_radius: 10.0}}
        rl_off_icon := View{
            width: 20 height: 20
            rl_icon := Svg{
                width: 20 height: 20 animating: false
                draw_svg.svg: file_resource(#(crate::chrome::icon("gear")))
                draw_svg.preserve_viewbox: true
            }
        }
        rl_on_icon := View{
            width: 20 height: 20 visible: false
            rl_icon_accent := Svg{
                width: 20 height: 20 animating: false
                draw_svg.svg: file_resource(#(crate::chrome::icon("gear_accent")))
                draw_svg.preserve_viewbox: true
                draw_svg.color: #(crate::chrome::ink("accent"))
            }
        }
        rl_hit := OcHit{draw_bg.border_radius: 10.0}
    }
    // Settings row text.
    let OcRowTitle = OcLabel{width: Fill text: "" draw_text +: {text_style +: {font_size: by(11.25, 9.75)}}}
    let OcRowHelp = OcMuted{width: Fill text: ""}
    // A text column (title + help) for the Fill side of a row.
    let OcRowText = View{width: Fill height: Fit flow: Down spacing: by(4, 2)}
    // A fixed trailing slot that right-aligns its control.
    let OcRowSlot = View{width: 160 height: Fit align: Align{x: 1.0 y: 0.5}}
    // A value button: text + chevron, its own hit (the web's select).
    let OcVbFace = if desk { RoundedView{draw_bg +: {color: mac_button border_radius: 3.0 border_size: 1.0 border_color: mac_border}} } else { View{} }
    let OcValueButton = View{
        width: Fit height: by(32, 28) flow: Overlay align: Align{x: 0.5 y: 0.5}
        OcVbFace{
            width: Fit height: Fill flow: Right spacing: by(4, 6) align: Align{y: 0.5} padding: Inset{left: by(8, 10) right: by(6, 7)}
            vb_text := OcLabel{text: ""}
            Svg{
                width: 13 height: 13 animating: false
                draw_svg.svg: file_resource(#(crate::chrome::icon("chev_down")))
                draw_svg.preserve_viewbox: true
            }
        }
        vb_hit := OcHit{}
    }
    // A26 — one display palette (the web's Theme select option,
    // PreferencesDialog.tsx:55-70): the radio and the name on the left, three
    // swatches of the palette (surface / accent / text) on the right, one hit
    // over the row. An Overlay of two aligned rows (a Fill spacer between Fit
    // siblings does not resolve here, #40b).
    let OcPaletteRow = View{
        width: Fill height: by(30, 24) flow: Overlay
        pl_left := View{
            width: Fill height: Fill flow: Right spacing: by(12, 8) align: Align{y: 0.5}
            pl_radio := OcRadio{}
            pl_title := OcRowTitle{width: Fit text: ""}
        }
        pl_right := View{
            width: Fill height: Fill flow: Right spacing: 4 align: Align{x: 1.0 y: 0.5}
            pl_sw_1 := RoundedView{width: by(18, 14) height: by(18, 14) draw_bg +: {color: #FFFFFF border_radius: by(5.0, 2.5) border_size: 1.0 border_color: #8080805A}}
            pl_sw_2 := RoundedView{width: by(18, 14) height: by(18, 14) draw_bg +: {color: #2F6FEB border_radius: by(5.0, 2.5) border_size: 1.0 border_color: #8080805A}}
            pl_sw_3 := RoundedView{width: by(18, 14) height: by(18, 14) draw_bg +: {color: #1C1F22 border_radius: by(5.0, 2.5) border_size: 1.0 border_color: #8080805A}}
        }
        pl_hit := OcHit{}
    }

    // A desktop's sheet: the nav is a sidebar (its outer corners follow the
    // sheet's), the sections are grouped rows on the content pane.
    let OcSetNavBase = if desk { RoundedAllView{draw_bg +: {color: mac_sidebar border_inset: vec4(1.0, 1.0, 0.0, 1.0) border_radius: vec4(5.0, 1.0, 1.0, 5.0)}} } else { View{} }
    let OcSection = if desk { RoundedView{padding: Inset{left: 14 right: 14} margin: Inset{bottom: 16} draw_bg +: {color: mac_surface border_radius: 5.0 border_size: 1.0 border_color: mac_border}} } else { View{} }
    let OcDoneFace = if desk { RoundedView{draw_bg +: {color: mac_button border_radius: 3.0 border_size: 1.0 border_color: mac_border}} } else { View{} }
    // A phone closes the panel from its head; a Mac's sheet from its foot,
    // with Preferences' Save beside Done.
    let OcSetCloseHead = if desk { View{width: 0 height: 0} } else {
        View{
            width: Fit height: Fit
            set_close_slot := View{
                width: 32 height: 32 flow: Overlay align: Align{x: 0.5 y: 0.5}
                View{
                    width: Fit height: Fit
                    Svg{
                        width: 14 height: 14 animating: false
                        draw_svg.svg: file_resource(#(crate::chrome::icon("x")))
                        draw_svg.preserve_viewbox: true
                    }
                }
                settings_close := OcHit{draw_bg.border_radius: 16.0}
            }
        }
    }
    let OcSetFoot = if desk {
        View{
            width: Fill height: Fit flow: Down
            OcRule{}
            set_foot_row := View{
                width: Fill height: 48 flow: Right spacing: 8 align: Align{x: 1.0 y: 0.5} padding: Inset{left: 20 right: 20}
                set_close_slot := View{
                    width: 72 height: 28 flow: Overlay align: Align{x: 0.5 y: 0.5}
                    RoundedView{
                        width: Fill height: Fill align: Align{x: 0.5 y: 0.5} draw_bg +: {color: mac_primary border_radius: 3.0}
                        set_done_label := OcLabel{text: "Done" draw_text +: {color: #fffffe}}
                    }
                    settings_close := OcHit{draw_bg.border_radius: 3.0 draw_bg.color_hover: #00000012 draw_bg.color_2_hover: #00000012 draw_bg.color_down: #00000020 draw_bg.color_2_down: #00000020}
                }
                prefs_save_slot := View{
                    width: 128 height: 28 flow: Overlay align: Align{x: 0.5 y: 0.5} visible: false
                    RoundedView{width: Fill height: Fill draw_bg +: {color: mac_primary border_radius: 3.0}}
                    OcLabel{text: "Save preferences" draw_text +: {color: #fffffe text_style +: {font_size: 9.75}}}
                    prefs_save := OcHit{draw_bg.border_radius: 3.0 draw_bg.color_hover: by(#00000000, #00000012) draw_bg.color_2_hover: by(#00000000, #00000012) draw_bg.color_down: by(#8080801F, #00000020) draw_bg.color_2_down: by(#8080801F, #00000020)}
                }
            }
        }
    } else { View{width: 0 height: 0 visible: false} }
    let OcPrefsSaveRow = if desk {
        View{
            width: Fill height: Fit flow: Down
            prefs_status := OcMuted{width: Fill text: ""}
        }
    } else {
        View{
            width: Fill height: Fit flow: Right spacing: 12 align: Align{y: 0.5}
            View{
                width: 148 height: 36 flow: Overlay align: Align{x: 0.5 y: 0.5}
                RoundedView{width: Fill height: Fill draw_bg +: {color: theme.color_bg_even border_radius: 9.0}}
                OcLabel{text: "Save preferences" draw_text +: {color: theme.color_fg_app text_style +: {font_size: 9.75}}}
                prefs_save := OcHit{draw_bg.border_radius: 9.0}
            }
            View{
                width: Fill height: Fit flow: Down
                prefs_status := OcMuted{width: Fill text: ""}
            }
        }
    }
    // A phone's link, a Mac's push button.
    let OcAdvancedButton = if desk {
        View{
            width: 92 height: 28 flow: Overlay align: Align{x: 0.5 y: 0.5}
            OcDoneFace{
                width: Fill height: Fill align: Align{x: 0.5 y: 0.5}
                OcLabel{text: "Advanced…"}
            }
            settings_advanced := OcHit{draw_bg.border_radius: 3.0}
        }
    } else {
        View{
            width: 96 height: 30 flow: Overlay align: Align{x: 0.0 y: 0.5}
            OcLabel{text: "Advanced…" draw_text +: {color: #(crate::chrome::ink("link")) text_style +: {font_size: 9.75}}}
            settings_advanced := OcHit{}
        }
    }
    // What stops the server: a phone's row is the control, a Mac's holds a push
    // button with the red word of something that can't be undone.
    let OcStopServerRow = if desk {
        View{
            width: Fill height: 48 flow: Right spacing: 12 align: Align{y: 0.5}
            OcLabel{width: Fill text: "Shuts down Octos on this computer"}
            View{
                width: 112 height: 28 flow: Overlay align: Align{x: 0.5 y: 0.5}
                RoundedView{width: Fill height: Fill draw_bg +: {color: mac_button border_radius: 3.0 border_size: 1.0 border_color: mac_border}}
                OcLabel{text: "Stop server…" draw_text +: {color: #(crate::desk::color("danger_button"))}}
                server_stop_request := OcHit{draw_bg.border_radius: 3.0}
            }
        }
    } else {
        View{
            width: Fill height: 66 flow: Overlay
            View{
                width: Fill height: Fill flow: Down spacing: 4 align: Align{y: 0.5}
                OcLabel{text: "Stop server…" draw_text +: {color: #(crate::chrome::ink("danger")) text_style +: {font_size: 11.25}}}
                OcRowHelp{text: "Shuts down Octos on this computer"}
            }
            server_stop_request := OcHit{}
        }
    }
    // A Mac sheet's surface, as a mounted sheet's (`desk::OcMacSheet`).
    let OcSheetPanel = if desk {
        RoundedShadowView{new_batch: true draw_bg +: {shadow_color: #x00000040 shadow_radius: 24.0 shadow_offset: vec2(0.0, 8.0)}}
    } else {
        RoundedView{}
    }
    mod.widgets.OcSettingsPanel = OcSheetPanel{
        width: Fill height: Fill flow: Right
        draw_bg +: {color: by(theme.color_bg_app, mac_surface) border_radius: by(16.0, 5.0) border_size: 1.0 border_color: theme.color_outset_1}

        // Desktop nav (the web's 188 px `.nav`): the title, one cell per section.
        set_nav := OcSetNavBase{
            width: by(188, 180) height: Fill flow: Down spacing: by(4, 1)
            padding: Inset{left: by(12, 8) right: by(12, 8) top: by(20, 0)}
            View{
                width: Fill height: by(Fit, 40) align: Align{y: 0.5} padding: Inset{left: by(12, 8) bottom: by(12, 0)}
                OcStrong{text: "Settings" draw_text +: {text_style +: {font_size: by(12.0, 11.25)}}}
            }
            set_nav_general := OcNavCell{nv_row +: {nv_icon +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("gear")))}} nv_label +: {text: "General"}}}
            set_nav_permissions := OcNavCell{nv_row +: {nv_icon +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("shield")))}} nv_label +: {text: "Permissions"}}}
            set_nav_model := OcNavCell{nv_row +: {nv_icon +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("code")))}} nv_label +: {text: "Model"}}}
            set_nav_capabilities := OcNavCell{nv_row +: {nv_icon +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("puzzle")))}} nv_label +: {text: "Capabilities"}}}
            set_nav_sandbox := OcNavCell{nv_row +: {nv_icon +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("cube")))}} nv_label +: {text: "Sandbox"}}}
            set_nav_connection := OcNavCell{nv_row +: {nv_icon +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("plug")))}} nv_label +: {text: "Connection"}}}
            set_nav_preferences := OcNavCell{nv_row +: {nv_icon +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("sliders")))}} nv_label +: {text: "Preferences"}}}
            set_nav_about := OcNavCell{nv_row +: {nv_icon +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("info")))}} nv_label +: {text: "About"}}}
        }
        // Phone rail (the board's 56 px icon rail): back, then the six chips.
        set_rail := View{
            width: 56 height: Fill flow: Down spacing: 10 align: Align{x: 0.5}
            padding: Inset{top: 10} visible: false
            View{
                width: 40 height: 40 flow: Overlay align: Align{x: 0.5 y: 0.5}
                Svg{
                    width: 20 height: 20 animating: false
                    draw_svg.svg: file_resource(#(crate::chrome::icon("back")))
                    draw_svg.preserve_viewbox: true
                }
                set_back := OcHit{draw_bg.border_radius: 10.0}
            }
            set_rail_general := OcRailCell{rl_off_icon +: {rl_icon +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("gear")))}}} rl_on_icon +: {rl_icon_accent +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("gear_accent")))}}}}
            set_rail_permissions := OcRailCell{rl_off_icon +: {rl_icon +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("shield")))}}} rl_on_icon +: {rl_icon_accent +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("shield_accent")))}}}}
            set_rail_model := OcRailCell{rl_off_icon +: {rl_icon +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("code")))}}} rl_on_icon +: {rl_icon_accent +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("code_accent")))}}}}
            set_rail_capabilities := OcRailCell{rl_off_icon +: {rl_icon +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("puzzle")))}}} rl_on_icon +: {rl_icon_accent +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("puzzle_accent")))}}}}
            set_rail_sandbox := OcRailCell{rl_off_icon +: {rl_icon +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("cube")))}}} rl_on_icon +: {rl_icon_accent +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("cube_accent")))}}}}
            set_rail_connection := OcRailCell{rl_off_icon +: {rl_icon +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("plug")))}}} rl_on_icon +: {rl_icon_accent +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("plug_accent")))}}}}
            set_rail_preferences := OcRailCell{rl_off_icon +: {rl_icon +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("sliders")))}}} rl_on_icon +: {rl_icon_accent +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("sliders_accent")))}}}}
            set_rail_about := OcRailCell{rl_off_icon +: {rl_icon +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("info")))}}} rl_on_icon +: {rl_icon_accent +: {draw_svg +: {svg: file_resource(#(crate::chrome::icon("info_accent")))}}}}
        }
        SolidView{width: 1 height: Fill draw_bg +: {color: theme.color_outset_1}}

        // The content: the section header, a rule, the scrolling options.
        View{
            width: Fill height: Fill flow: Down
            View{
                width: Fill height: by(56, 40) flow: Right align: Align{y: 0.5} padding: Inset{left: by(24, 20) right: by(12, 8)}
                set_title := OcStrong{width: Fill text: "General" draw_text +: {text_style +: {font_size: by(13.5, 11.25)}}}
                OcSetCloseHead{}
            }
            OcRule{}
            // A ScrollYView (as the board-3 dialog bodies, ui::body_open_id):
            // a section taller than the dialog scrolls instead of clipping
            // its last rows (Preferences with Language + Palette cut "Save
            // preferences" to 6 px). Help text keeps wrapping: its rows are
            // width-Fill inside the body's bounded width.
            set_body := ScrollYView{
                width: Fill height: Fill flow: Down
                padding: Inset{left: by(24, 20) right: by(24, 20) top: by(4, 16) bottom: 16}

                // ----- General (board 6)
                sec_general := OcSection{
                    width: Fill height: Fit flow: Down
                    // A25: the web's toggle row (GeneralSettingsContent.tsx
                    // :213-247) on board 2's toggle: the toggle while the OS
                    // can answer (aria-pressed = on/off), "Enabling…" while
                    // its permission prompt waits, "Unavailable" when this
                    // process cannot post notices; the message under it
                    // (role=status), red when it is an error (role=alert).
                    notify_row := View{
                        width: Fill height: Fit flow: Down spacing: 2 padding: Inset{top: by(10, 7) bottom: by(14, 9)}
                        View{
                            width: Fill height: by(32, 28) flow: Overlay
                            View{width: Fill height: Fill align: Align{y: 0.5} OcRowTitle{width: Fit text: "Desktop notifications"}}
                            View{
                                width: Fill height: Fill align: Align{x: 1.0 y: 0.5}
                                tg_notify := OcToggle{}
                                notify_state := OcMuted{text: "" visible: false draw_text +: {text_style +: {font_size: by(10.5, 9.0)}}}
                            }
                        }
                        // Help text wraps only as a direct child of a Down
                        // flow (inside a Right/Overlay row it stays one line).
                        View{
                            width: Fill height: Fit flow: Down padding: Inset{right: by(64, 44)}
                            notify_help := OcRowHelp{text: "Notify when a turn needs you or finishes while OctosCode is in the background"}
                            notify_alert := OcRowHelp{text: "" visible: false draw_text +: {color: #(crate::chrome::ink("danger"))}}
                        }
                    }
                    set_server_rule := OcRule{}
                    // A9: the web's "Octos server" row (GeneralSettingsContent
                    // .tsx:150-168): the title over the connection state (a
                    // status dot + one of five states), the origin on the
                    // right. One layout at every width (the state moved under
                    // the title, so the origin alone fits the phone row).
                    set_server_row := View{
                        width: Fill height: Fit flow: Overlay padding: Inset{top: by(12, 8) bottom: by(12, 8)}
                        View{
                            width: Fill height: Fit flow: Down spacing: by(5, 2)
                            OcRowTitle{width: Fit text: "Octos server"}
                            View{
                                width: Fit height: Fit flow: Right spacing: 7 align: Align{y: 0.5}
                                set_server_dot_ok := RoundedView{width: 8 height: 8 draw_bg +: {color: #22C55E border_radius: 4.0}}
                                set_server_dot_busy := RoundedView{width: 8 height: 8 visible: false draw_bg +: {color: #F59E0B border_radius: 4.0}}
                                set_server_dot_err := RoundedView{width: 8 height: 8 visible: false draw_bg +: {color: #EC1313 border_radius: 4.0}}
                                set_server_dot_idle := RoundedView{width: 8 height: 8 visible: false draw_bg +: {color: #8E8E93 border_radius: 4.0}}
                                set_server_status := OcMuted{text: "Connected"}
                            }
                        }
                        View{
                            width: Fill height: Fill align: Align{x: 1.0 y: 0.5}
                            set_server_value := OcLabel{text: "" draw_text +: {text_style +: {font_size: 9.75}}}
                        }
                    }
                    // A9: "Current workspace" / "Profile", shown only when known
                    // (GeneralSettingsContent.tsx:170-200).
                    set_ws_row := View{
                        width: Fill height: Fit flow: Down visible: false
                        OcRule{}
                        View{
                            width: Fill height: Fit flow: Overlay padding: Inset{top: by(12, 8) bottom: by(12, 8)}
                            View{
                                width: Fill height: Fit flow: Down spacing: by(5, 2) padding: Inset{right: 120}
                                OcRowTitle{width: Fit text: "Current workspace"}
                                set_ws_path := OcMuted{width: Fill text: ""}
                            }
                            View{
                                width: Fill height: Fill align: Align{x: 1.0 y: 0.5}
                                set_ws_value := OcLabel{text: "" draw_text +: {text_style +: {font_size: 9.75}}}
                            }
                        }
                    }
                    set_profile_row := View{
                        width: Fill height: Fit flow: Down visible: false
                        OcRule{}
                        View{
                            width: Fill height: Fit flow: Overlay padding: Inset{top: by(12, 8) bottom: by(12, 8)}
                            View{
                                width: Fill height: Fit flow: Down spacing: by(5, 2) padding: Inset{right: 120}
                                OcRowTitle{width: Fit text: "Profile"}
                                OcMuted{width: Fill text: "The Octos profile backing this session."}
                            }
                            View{
                                width: Fill height: Fill align: Align{x: 1.0 y: 0.5}
                                set_profile_value := OcLabel{text: "" draw_text +: {text_style +: {font_size: 9.75}}}
                            }
                        }
                    }
                    set_stop_row := View{
                        width: Fill height: Fit flow: Down
                        OcRule{}
                        OcStopServerRow{}
                    }
                }

                // ----- Permissions (board 8). A15: the help says what octos
                // enforces — on-request asks only when its command policy
                // flags a command (sudo, rm -rf, force push, hard reset), and
                // `never` refuses those instead of approving them; the
                // readback under the presets is the server's own report.
                sec_permissions := OcSection{
                    width: Fill height: Fit flow: Down visible: false
                    View{
                        width: Fill height: Fit flow: Overlay margin: Inset{top: 6}
                        View{
                            width: Fill height: Fit flow: Down spacing: 2 padding: Inset{top: by(10, 7) bottom: by(10, 7)}
                            View{
                                width: Fill height: by(26, 20) flow: Right spacing: by(12, 8) align: Align{y: 0.5}
                                pm_ask_radio := OcRadio{}
                                OcRowTitle{text: "Ask for approval"}
                            }
                            View{
                                width: Fill height: Fit flow: Down padding: Inset{left: by(30, 22)}
                                OcRowHelp{text: "No network · asks before risky commands"}
                            }
                        }
                        perm_ask := OcHit{}
                    }
                    View{
                        width: Fill height: Fit flow: Overlay
                        View{
                            width: Fill height: Fit flow: Down spacing: 2 padding: Inset{top: by(10, 7) bottom: by(10, 7)}
                            View{
                                width: Fill height: by(26, 20) flow: Right spacing: by(12, 8) align: Align{y: 0.5}
                                pm_ws_radio := OcRadio{}
                                OcRowTitle{text: "Auto-approve in workspace"}
                            }
                            View{
                                width: Fill height: Fit flow: Down padding: Inset{left: by(30, 22)}
                                OcRowHelp{text: "No network · never asks, refuses risky commands"}
                            }
                        }
                        perm_workspace := OcHit{}
                    }
                    View{
                        width: Fill height: Fit flow: Overlay margin: Inset{bottom: 6}
                        View{
                            width: Fill height: Fit flow: Down spacing: 2 padding: Inset{top: by(10, 7) bottom: by(10, 7)}
                            View{
                                width: Fill height: by(26, 20) flow: Right spacing: by(12, 8) align: Align{y: 0.5}
                                pm_full_radio := OcRadio{}
                                OcRowTitle{text: "Full access"}
                            }
                            View{
                                width: Fill height: Fit flow: Down padding: Inset{left: by(30, 22)}
                                OcRowHelp{text: "No prompts · full read/write/network"}
                            }
                        }
                        perm_full := OcHit{}
                    }
                    // What Octos runs when none of the three says it: no choice
                    // to make, so it has no hit.
                    perm_custom := View{
                        width: Fill height: Fit flow: Down spacing: 2 visible: false padding: Inset{top: 7 bottom: 7} margin: Inset{bottom: 6}
                        View{
                            width: Fill height: 20 flow: Right spacing: 8 align: Align{y: 0.5}
                            pm_custom_radio := OcRadio{}
                            OcRowTitle{text: "Custom"}
                        }
                        View{
                            width: Fill height: Fit flow: Down padding: Inset{left: 22}
                            perm_custom_help := OcRowHelp{text: ""}
                        }
                    }
                    OcRule{}
                    View{
                        width: Fill height: Fit flow: Down spacing: 6 padding: Inset{top: by(14, 8) bottom: by(0, 8)}
                        set_perm_readback := OcMuted{width: Fill text: "Server: permissions not reported yet"}
                        set_perm_state := OcMuted{width: Fill text: "" visible: false}
                        OcAdvancedButton{}
                    }
                }

                // ----- Model (board 11)
                sec_model := OcSection{
                    width: Fill height: Fit flow: Down visible: false
                    View{
                        width: Fill height: by(52, 44) flow: Right align: Align{y: 0.5}
                        OcRowTitle{width: by(Fill, 120) text: "Model"}
                        OcRowSlot{width: by(200, Fill) set_model := OcValueButton{}}
                    }
                    OcRule{}
                    View{
                        width: Fill height: Fit flow: Down spacing: by(10, 4) padding: Inset{top: by(14, 8) bottom: by(14, 8)}
                        View{
                            width: Fill height: by(34, 28) flow: Right align: Align{y: 0.5}
                            OcRowTitle{width: Fit text: "Thinking"}
                            View{width: Fill height: 1}
                            View{
                                width: by(188, 160) height: by(34, 28) align: Align{x: 1.0 y: 0.5}
                                RoundedView{
                                    width: Fit height: by(34, 28) flow: Right padding: 2
                                    draw_bg +: {color: by(phone_selected, mac_selected) border_radius: by(9.0, 3.5)}
                                    th_off := OcSegment{width: by(60, 48)}
                                    th_on := OcSegment{width: by(60, 48)}
                                    th_high := OcSegment{width: by(60, 48)}
                                }
                            }
                        }
                        OcRowHelp{text: "Shows the model's reasoning while it works"}
                    }
                    // A5: the web's Settings > Models section opens with the
                    // profile model picker (App.tsx:3555 ModelsSettingsContent);
                    // here that is the Models dialog (screens::dialog), opened
                    // over Settings and closed back to it. Shown when the server
                    // advertises profile/llm/list (the /model gate).
                    set_models_row := View{
                        width: Fill height: Fit flow: Down visible: false
                        OcRule{}
                        View{
                            width: Fill height: Fit flow: Down spacing: 2 padding: Inset{top: by(12, 7) bottom: by(14, 9)}
                            View{
                                width: Fill height: by(34, 28) flow: Overlay
                                View{width: Fill height: Fill align: Align{y: 0.5} OcRowTitle{width: Fit text: "All models"}}
                                View{
                                    width: Fill height: Fill align: Align{x: 1.0 y: 0.5}
                                    View{
                                        width: by(112, 72) height: by(32, 28) flow: Overlay align: Align{x: 0.5 y: 0.5}
                                        RoundedView{width: Fill height: Fill draw_bg +: {color: by(theme.color_bg_app, mac_button) border_radius: by(9.0, 3.0) border_size: 1.0 border_color: theme.color_outset_1}}
                                        OcLabel{text: "Open" draw_text +: {text_style +: {font_size: 9.75}}}
                                        set_models_manage := OcHit{draw_bg.border_radius: by(9.0, 3.0)}
                                    }
                                }
                            }
                            View{
                                width: Fill height: Fit flow: Down padding: Inset{right: by(124, 84)}
                                OcRowHelp{text: "Each provider's models"}
                            }
                        }
                    }
                    // #A2 (board 1 screens 6-7): the web's "Model providers"
                    // (ModelManagementSection.tsx:1263): its Edit opens the
                    // provider editor (screens::board1 `b1.open.provider`).
                    OcRule{}
                    View{
                        width: Fill height: Fit flow: Down spacing: 2 padding: Inset{top: by(12, 7) bottom: by(14, 9)}
                        View{
                            width: Fill height: by(34, 28) flow: Overlay
                            View{width: Fill height: Fill align: Align{y: 0.5} OcRowTitle{width: Fit text: "Model providers"}}
                            View{
                                width: Fill height: Fill align: Align{x: 1.0 y: 0.5}
                                set_provider_edit := View{
                                    width: by(112, 72) height: by(32, 28) flow: Overlay align: Align{x: 0.5 y: 0.5}
                                    RoundedView{width: Fill height: Fill draw_bg +: {color: by(theme.color_bg_app, mac_button) border_radius: by(9.0, 3.0) border_size: 1.0 border_color: theme.color_outset_1}}
                                    OcLabel{text: "Edit" draw_text +: {text_style +: {font_size: 9.75}}}
                                    b1_set_provider := OcHit{draw_bg.border_radius: by(9.0, 3.0)}
                                }
                                set_provider_open := View{
                                    width: 150 height: 28 flow: Overlay align: Align{x: 0.5 y: 0.5} visible: false
                                    RoundedView{width: Fill height: Fill draw_bg +: {color: mac_button border_radius: 3.0 border_size: 1.0 border_color: theme.color_outset_1}}
                                    OcLabel{text: "Open AI Providers…" draw_text +: {text_style +: {font_size: 9.75}}}
                                    set_provider_open_hit := OcHit{draw_bg.border_radius: 3.0}
                                }
                            }
                        }
                        View{
                            width: Fill height: Fit flow: Down padding: Inset{right: by(124, 84)}
                            set_provider_help := View{width: Fill height: Fit OcRowHelp{text: "The provider route and its API key"}}
                            set_provider_hosted := View{width: Fill height: Fit visible: false OcRowHelp{text: "Set up in AI Providers."}}
                        }
                    }
                }

                // ----- Capabilities: separate entries for Skills, MCP, Tools and Memory.
                // Each row is Settings > Model's "All models" row (title, an
                // "Open" pill, help under it) and opens the EXISTING surface
                // (`settings::CAPABILITY_ROWS`); a row shows only when the
                // server advertises the method its surface reads.
                sec_capabilities := OcSection{
                    width: Fill height: Fit flow: Down visible: false
                    set_cap_skills_row := View{
                        width: Fill height: Fit flow: Down spacing: 2 padding: Inset{top: by(12, 7) bottom: by(14, 9)}
                        View{
                            width: Fill height: by(34, 28) flow: Overlay
                            View{width: Fill height: Fill align: Align{y: 0.5} OcRowTitle{width: Fit text: "Skills"}}
                            View{
                                width: Fill height: Fill align: Align{x: 1.0 y: 0.5}
                                View{
                                    width: by(112, 72) height: by(32, 28) flow: Overlay align: Align{x: 0.5 y: 0.5}
                                    RoundedView{width: Fill height: Fill draw_bg +: {color: by(theme.color_bg_app, mac_button) border_radius: by(9.0, 3.0) border_size: 1.0 border_color: theme.color_outset_1}}
                                    OcLabel{text: "Open" draw_text +: {text_style +: {font_size: 9.75}}}
                                    set_cap_skills := OcHit{draw_bg.border_radius: by(9.0, 3.0)}
                                }
                            }
                        }
                        View{
                            width: Fill height: Fit flow: Down padding: Inset{right: by(124, 84)}
                            OcRowHelp{text: "Installed skills, the skill registry and background jobs."}
                        }
                    }
                    set_cap_rule_mcp := View{width: Fill height: Fit OcRule{}}
                    set_cap_mcp_row := View{
                        width: Fill height: Fit flow: Down spacing: 2 padding: Inset{top: by(12, 7) bottom: by(14, 9)}
                        View{
                            width: Fill height: by(34, 28) flow: Overlay
                            View{width: Fill height: Fill align: Align{y: 0.5} OcRowTitle{width: Fit text: "MCP servers"}}
                            View{
                                width: Fill height: Fill align: Align{x: 1.0 y: 0.5}
                                View{
                                    width: by(112, 72) height: by(32, 28) flow: Overlay align: Align{x: 0.5 y: 0.5}
                                    RoundedView{width: Fill height: Fill draw_bg +: {color: by(theme.color_bg_app, mac_button) border_radius: by(9.0, 3.0) border_size: 1.0 border_color: theme.color_outset_1}}
                                    OcLabel{text: "Open" draw_text +: {text_style +: {font_size: 9.75}}}
                                    set_cap_mcp := OcHit{draw_bg.border_radius: by(9.0, 3.0)}
                                }
                            }
                        }
                        View{
                            width: Fill height: Fit flow: Down padding: Inset{right: by(124, 84)}
                            OcRowHelp{text: "The status this server reports. Servers are configured on the server."}
                        }
                    }
                    set_cap_rule_tools := View{width: Fill height: Fit OcRule{}}
                    set_cap_tools_row := View{
                        width: Fill height: Fit flow: Down spacing: 2 padding: Inset{top: by(12, 7) bottom: by(14, 9)}
                        View{
                            width: Fill height: by(34, 28) flow: Overlay
                            View{width: Fill height: Fill align: Align{y: 0.5} OcRowTitle{width: Fit text: "Tools"}}
                            View{
                                width: Fill height: Fill align: Align{x: 1.0 y: 0.5}
                                View{
                                    width: by(112, 72) height: by(32, 28) flow: Overlay align: Align{x: 0.5 y: 0.5}
                                    RoundedView{width: Fill height: Fill draw_bg +: {color: by(theme.color_bg_app, mac_button) border_radius: by(9.0, 3.0) border_size: 1.0 border_color: theme.color_outset_1}}
                                    OcLabel{text: "Open" draw_text +: {text_style +: {font_size: 9.75}}}
                                    set_cap_tools := OcHit{draw_bg.border_radius: by(9.0, 3.0)}
                                }
                            }
                        }
                        View{
                            width: Fill height: Fit flow: Down padding: Inset{right: by(124, 84)}
                            OcRowHelp{text: "Executable tools available to this session."}
                        }
                    }
                    // A36b (board 5) — Memory: the Session profile's memory dialog.
                    set_cap_rule_memory := View{width: Fill height: Fit OcRule{}}
                    set_cap_memory_row := View{
                        width: Fill height: Fit flow: Down spacing: 2 padding: Inset{top: by(12, 7) bottom: by(14, 9)}
                        View{
                            width: Fill height: by(34, 28) flow: Overlay
                            View{width: Fill height: Fill align: Align{y: 0.5} OcRowTitle{width: Fit text: "Memory"}}
                            View{
                                width: Fill height: Fill align: Align{x: 1.0 y: 0.5}
                                View{
                                    width: by(112, 72) height: by(32, 28) flow: Overlay align: Align{x: 0.5 y: 0.5}
                                    RoundedView{width: Fill height: Fill draw_bg +: {color: by(theme.color_bg_app, mac_button) border_radius: by(9.0, 3.0) border_size: 1.0 border_color: theme.color_outset_1}}
                                    OcLabel{text: "Open" draw_text +: {text_style +: {font_size: 9.75}}}
                                    set_cap_memory := OcHit{draw_bg.border_radius: by(9.0, 3.0)}
                                }
                            }
                        }
                        View{
                            width: Fill height: Fit flow: Down padding: Inset{right: by(124, 84)}
                            OcRowHelp{text: "What Octos remembers for this profile: notes, entities and search."}
                        }
                    }
                    // Nothing advertised: say so instead of an empty section.
                    set_cap_none := View{
                        width: Fill height: Fit flow: Down padding: Inset{top: by(14, 8) bottom: by(14, 8)} visible: false
                        OcRowHelp{text: "This server offers no skills, MCP status, tools or memory."}
                    }
                }

                // ----- Sandbox (board 9): the new-chat sandbox defaults.
                sec_sandbox := OcSection{
                    width: Fill height: Fit flow: Down visible: false
                    View{
                        width: Fill height: Fit flow: Down spacing: 2 padding: Inset{top: by(10, 7) bottom: by(14, 9)}
                        View{
                            width: Fill height: by(32, 28) flow: Overlay
                            View{width: Fill height: Fill align: Align{y: 0.5} OcRowTitle{width: Fit text: "Workspace write"}}
                            View{width: Fill height: Fill align: Align{x: 1.0 y: 0.5} tg_sb_write := OcToggle{}}
                        }
                        // Help text wraps only as a direct child of a Down
                        // flow (inside a Right/Overlay row it stays one line).
                        View{
                            width: Fill height: Fit flow: Down padding: Inset{right: by(64, 44)}
                            OcRowHelp{text: "Allow writes inside the workspace"}
                        }
                    }
                    OcRule{}
                    View{
                        width: Fill height: Fit flow: Down spacing: 2 padding: Inset{top: by(10, 7) bottom: by(14, 9)}
                        View{
                            width: Fill height: by(32, 28) flow: Overlay
                            View{width: Fill height: Fill align: Align{y: 0.5} OcRowTitle{width: Fit text: "Network access"}}
                            View{width: Fill height: Fill align: Align{x: 1.0 y: 0.5} tg_sb_network := OcToggle{}}
                        }
                        // Help text wraps only as a direct child of a Down
                        // flow (inside a Right/Overlay row it stays one line).
                        View{
                            width: Fill height: Fit flow: Down padding: Inset{right: by(64, 44)}
                            OcRowHelp{text: "Allow outbound network requests"}
                        }
                    }
                    OcRule{}
                    View{
                        width: Fill height: Fit flow: Down spacing: 2 padding: Inset{top: by(10, 7) bottom: by(14, 9)}
                        View{
                            width: Fill height: by(32, 28) flow: Overlay
                            View{width: Fill height: Fill align: Align{y: 0.5} OcRowTitle{width: Fit text: "Session sandbox"}}
                            View{width: Fill height: Fill align: Align{x: 1.0 y: 0.5} tg_sb_read := OcToggle{}}
                        }
                        // Help text wraps only as a direct child of a Down
                        // flow (inside a Right/Overlay row it stays one line).
                        View{
                            width: Fill height: Fit flow: Down padding: Inset{right: by(64, 44)}
                            OcRowHelp{text: "Open new chats in the server's session sandbox"}
                        }
                    }
                    OcRule{}
                    View{
                        width: Fill height: Fit padding: Inset{top: by(16, 8) bottom: by(0, 8)}
                        OcMuted{width: Fill text: "Re-opening a session never re-applies these defaults. They apply once, when the session is created."}
                    }
                }

                // ----- Connection
                sec_connection := OcSection{
                    width: Fill height: Fit flow: Down visible: false
                    View{
                        width: Fill height: Fit padding: Inset{top: by(14, 8) bottom: by(14, 8)}
                        OcRowText{
                            OcRowTitle{text: "Octos server"}
                            set_conn_value := OcRowHelp{text: ""}
                        }
                    }
                    OcRule{}
                    // A9: the web's Connection row (GeneralSettingsContent.tsx
                    // :286-313): Disconnect keeps the server remembered;
                    // Forget server removes it and its saved token. Each asks
                    // first while work is unfinished or a draft would be lost
                    // (screens::a9_settings, LeaveConnectionDialog.tsx).
                    View{
                        width: Fill height: Fit flow: Down spacing: 6 padding: Inset{top: by(12, 7) bottom: by(14, 9)}
                        OcRowTitle{width: Fit text: "Connection"}
                        View{
                            width: Fill height: Fit flow: Down
                            OcRowHelp{text: "Disconnect keeps this server remembered. Forget removes the saved server and its saved access token."}
                        }
                        View{
                            width: Fill height: Fit flow: Right spacing: 10 margin: Inset{top: 6}
                            View{
                                width: by(112, 88) height: by(36, 28) flow: Overlay align: Align{x: 0.5 y: 0.5}
                                RoundedView{width: Fill height: Fill draw_bg +: {color: by(theme.color_bg_even, mac_button) border_radius: by(9.0, 3.0) border_size: by(0.0, 1.0) border_color: by(#00000000, mac_border)}}
                                OcLabel{text: "Disconnect" draw_text +: {text_style +: {font_size: 9.75}}}
                                settings_disconnect := OcHit{draw_bg.border_radius: by(9.0, 3.0)}
                            }
                            View{
                                width: by(120, 104) height: by(36, 28) flow: Overlay align: Align{x: 0.5 y: 0.5}
                                RoundedView{width: Fill height: Fill draw_bg +: {color: by(theme.color_bg_app, mac_button) border_radius: by(9.0, 3.0) border_size: 1.0 border_color: theme.color_outset_1}}
                                OcLabel{text: "Forget server" draw_text +: {color: by(#(crate::chrome::ink("danger_strong")), #(crate::desk::color("danger_button"))) text_style +: {font_size: 9.75}}}
                                settings_forget := OcHit{draw_bg.border_radius: by(9.0, 3.0)}
                            }
                        }
                    }
                    // #A2 (board 1 screen 5): how this device signs in — the
                    // pairing record and Forget (screens::board1
                    // `b1.open.connection`).
                    OcRule{}
                    View{
                        width: Fill height: Fit flow: Down spacing: 2 padding: Inset{top: by(12, 7) bottom: by(14, 9)}
                        View{
                            width: Fill height: by(34, 28) flow: Overlay
                            View{width: Fill height: Fill align: Align{y: 0.5} OcRowTitle{width: Fit text: "This device"}}
                            View{
                                width: Fill height: Fill align: Align{x: 1.0 y: 0.5}
                                View{
                                    width: by(112, 72) height: by(32, 28) flow: Overlay align: Align{x: 0.5 y: 0.5}
                                    RoundedView{width: Fill height: Fill draw_bg +: {color: by(theme.color_bg_app, mac_button) border_radius: by(9.0, 3.0) border_size: 1.0 border_color: theme.color_outset_1}}
                                    OcLabel{text: "Details" draw_text +: {text_style +: {font_size: 9.75}}}
                                    b1_set_connection := OcHit{draw_bg.border_radius: by(9.0, 3.0)}
                                }
                            }
                        }
                        View{
                            width: Fill height: Fit flow: Down padding: Inset{right: by(124, 84)}
                            OcRowHelp{text: "Pairing and the saved access token"}
                        }
                    }
                }

                // ----- Preferences (A9: the web's "Browser preferences",
                // PreferencesDialog.tsx; screens::a9_prefs). Changes apply at
                // once; Save writes only the display whitelist.
                sec_preferences := OcSection{
                    width: Fill height: Fit flow: Down visible: false
                    // A24: Language — the web dialog's first field
                    // (PreferencesDialog.tsx:42-55, its options "English" /
                    // "简体中文"); a choice re-renders every surface at once.
                    View{
                        width: Fill height: Fit flow: Down padding: Inset{top: by(6, 8) bottom: 8}
                        View{
                            width: Fill height: by(32, 28) flow: Overlay
                            View{width: Fill height: Fill align: Align{y: 0.5} OcRowTitle{width: Fit text: "Language"}}
                            View{
                                width: Fill height: Fill align: Align{x: 1.0 y: 0.5}
                                RoundedView{
                                    width: Fit height: Fill flow: Right padding: 2
                                    draw_bg +: {color: by(phone_selected, mac_selected) border_radius: by(9.0, 3.5)}
                                    lang_en := OcSegment{width: by(84, 72)}
                                    lang_zh := OcSegment{width: by(84, 72)}
                                }
                            }
                        }
                    }
                    OcRule{}
                    // Appearance modes and named themes are one choice. Save
                    // remembers the selected value along with language and Vim.
                    View{
                        width: Fill height: Fit flow: Down spacing: 0 padding: Inset{top: 8 bottom: 6}
                        pal_title := OcRowTitle{width: Fit text: "Theme"}
                        View{
                            width: Fill height: Fit flow: Down padding: Inset{top: 2 bottom: by(2, 6) right: 24}
                            pal_help := OcRowHelp{text: "Choose System, Light, Dark, or a named dark theme. Save remembers your choice."}
                        }
                        pal_system := OcPaletteRow{
                            pl_left +: {pl_title +: {text: "System"}}
                            pl_right +: {pl_sw_1 +: {draw_bg +: {color: #FFFFFF}} pl_sw_2 +: {draw_bg +: {color: #2F6FEB}} pl_sw_3 +: {draw_bg +: {color: #1C1F22}}}
                        }
                        pal_light := OcPaletteRow{
                            pl_left +: {pl_title +: {text: "Light"}}
                            pl_right +: {pl_sw_1 +: {draw_bg +: {color: #FFFFFF}} pl_sw_2 +: {draw_bg +: {color: #2F6FEB}} pl_sw_3 +: {draw_bg +: {color: #F7F7F8}}}
                        }
                        pal_dark := OcPaletteRow{
                            pl_left +: {pl_title +: {text: "Dark"}}
                            pl_right +: {pl_sw_1 +: {draw_bg +: {color: #1C1F22}} pl_sw_2 +: {draw_bg +: {color: #x679EFE}} pl_sw_3 +: {draw_bg +: {color: #F5F5F7}}}
                        }
                        pal_codex := OcPaletteRow{
                            pl_left +: {pl_title +: {text: "Codex"}}
                            pl_right +: {pl_sw_1 +: {draw_bg +: {color: #x0F1218}} pl_sw_2 +: {draw_bg +: {color: #x6EBCFF}} pl_sw_3 +: {draw_bg +: {color: #xECEFF4}}}
                        }
                        pal_claude := OcPaletteRow{
                            pl_left +: {pl_title +: {text: "Claude"}}
                            pl_right +: {pl_sw_1 +: {draw_bg +: {color: #x261F1A}} pl_sw_2 +: {draw_bg +: {color: #xF28F5D}} pl_sw_3 +: {draw_bg +: {color: #xF4F1EA}}}
                        }
                        pal_slate := OcPaletteRow{
                            pl_left +: {pl_title +: {text: "Slate"}}
                            pl_right +: {pl_sw_1 +: {draw_bg +: {color: #x141923}} pl_sw_2 +: {draw_bg +: {color: #x6397FF}} pl_sw_3 +: {draw_bg +: {color: #xE6ECF2}}}
                        }
                        pal_solarized := OcPaletteRow{
                            pl_left +: {pl_title +: {text: "Solarized"}}
                            pl_right +: {pl_sw_1 +: {draw_bg +: {color: #x002B36}} pl_sw_2 +: {draw_bg +: {color: #x268BD2}} pl_sw_3 +: {draw_bg +: {color: #xEEE8D5}}}
                        }
                    }
                    OcRule{}
                    View{
                        width: Fill height: Fit flow: Down spacing: 2 padding: Inset{top: 8 bottom: 8}
                        View{
                            width: Fill height: by(32, 28) flow: Overlay
                            View{width: Fill height: Fill align: Align{y: 0.5} OcRowTitle{width: Fit text: "Vim editing"}}
                            View{width: Fill height: Fill align: Align{x: 1.0 y: 0.5} tg_vim := OcToggle{}}
                        }
                        View{
                            width: Fill height: Fit flow: Down padding: Inset{right: by(64, 44)}
                            OcRowHelp{text: "Use Vim-style normal and insert modes in the composer."}
                        }
                    }
                }

                // ----- About
                sec_about := OcSection{
                    width: Fill height: Fit flow: Down visible: false
                    View{
                        width: Fill height: Fit padding: Inset{top: by(14, 8) bottom: by(14, 8)}
                        OcRowText{
                            OcRowTitle{text: "OctosCode"}
                            set_about_version := OcRowHelp{text: ""}
                        }
                    }
                    set_about_rule := OcRule{}
                    set_about_server_row := View{
                        width: Fill height: Fit padding: Inset{top: by(14, 8) bottom: by(14, 8)}
                        OcRowText{
                            OcRowTitle{text: "Server"}
                            set_about_server := OcRowHelp{text: ""}
                        }
                    }
                }
            }
            // The Preferences footer (the web dialog's fixed footer: the body scrolls,
            // Save stays in view). Shown only while Preferences is the section.
            set_footer := View{
                width: Fill height: Fit flow: Down visible: false padding: Inset{left: by(24, 20) right: by(24, 20) top: 0 bottom: 0}
                OcRule{}
                View{
                    width: Fill height: Fit flow: Down spacing: by(10, 8) padding: Inset{top: by(10, 8) bottom: by(8, 12)}
                    prefs_help := View{
                        width: Fill height: Fit flow: Down
                        OcRowHelp{text: "Changes apply immediately. Save remembers them on this device; no server configuration, credentials or conversations are stored."}
                    }
                    OcPrefsSaveRow{}
                }
            }
            OcSetFoot{}
        }
    }

    // The command palette's field: the theme's on a phone, a Mac's white field
    // under a hairline with the focus ring in the accent on a desktop.
    let OcPaletteFieldMac = TextInput{
        margin: 0
        padding: Inset{left: 8 right: 8 top: 6 bottom: 6}
        draw_bg.color: mac_field
        draw_bg.color_hover: mac_field
        draw_bg.color_focus: mac_field
        draw_bg.color_down: mac_field
        draw_bg.color_empty: mac_field
        draw_bg.color_disabled: mac_field
        draw_bg.border_radius: 3.0
        draw_bg.border_size: 1.0
        draw_bg.border_color: mac_border
        draw_bg.border_color_2: mac_border
        draw_bg.border_color_2_hover: mac_border
        draw_bg.border_color_2_focus: mac_primary
        draw_bg.border_color_2_down: mac_border
        draw_bg.border_color_2_empty: mac_border
        draw_bg.border_color_2_disabled: mac_border
        draw_bg.border_color_hover: mac_border
        draw_bg.border_color_focus: mac_primary
        draw_bg.border_color_down: mac_border
        draw_bg.border_color_empty: mac_border
        draw_bg.border_color_disabled: mac_border
        draw_text.color: theme.color_fg_app
        draw_text.color_hover: theme.color_fg_app
        draw_text.color_focus: theme.color_fg_app
        draw_text.color_down: theme.color_fg_app
        draw_text.color_empty: mac_placeholder
        draw_text.color_empty_hover: mac_placeholder
        draw_text.color_empty_focus: mac_placeholder
        draw_text.color_disabled: mac_muted
        draw_text.text_style: TextStyle{font_family: OcFace400 font_size: 9.75 line_spacing: 1.2}
        draw_cursor.color: mac_primary
    }
    mod.widgets.OcPaletteField = if desk { OcPaletteFieldMac{} } else { TextInput{} }

    // Board 7: the Stop-server confirm (the web's ModalSurface dialog).
    // A question before something goes for good: on a Mac the destructive word
    // comes first and Cancel is the blue default.
    let OcStopActions = if desk {
        View{
            width: Fill height: 28 flow: Right spacing: 8 align: Align{x: 0.5 y: 0.5} margin: Inset{top: 16}
            stop_confirm_slot := View{
                width: Fill height: 28 flow: Overlay align: Align{x: 0.5 y: 0.5}
                RoundedView{width: Fill height: Fill draw_bg +: {color: mac_button border_radius: 3.0 border_size: 1.0 border_color: mac_border}}
                stop_confirm_label := OcLabel{text: "Stop server" draw_text +: {color: #(crate::desk::color("danger_button"))}}
                server_stop_confirm := OcHit{draw_bg.border_radius: 3.0}
            }
            stop_cancel_slot := View{
                width: Fill height: 28 flow: Overlay align: Align{x: 0.5 y: 0.5}
                RoundedView{width: Fill height: Fill draw_bg +: {color: mac_primary border_radius: 3.0}}
                OcLabel{text: "Cancel" draw_text +: {color: #fffffe}}
                server_stop_cancel := OcHit{draw_bg.border_radius: 3.0 draw_bg.color_hover: #00000012 draw_bg.color_2_hover: #00000012 draw_bg.color_down: #00000020 draw_bg.color_2_down: #00000020}
            }
        }
    } else {
        View{
            width: Fill height: 44 flow: Right spacing: 12 align: Align{x: 0.5 y: 0.5} margin: Inset{top: 10}
            stop_cancel_slot := View{
                width: Fill height: 44 flow: Overlay align: Align{x: 0.5 y: 0.5}
                RoundedView{width: Fill height: Fill draw_bg +: {color: theme.color_bg_app border_radius: 12.0 border_size: 1.0 border_color: theme.color_fg_app}}
                OcMedium{text: "Cancel"}
                server_stop_cancel := OcHit{draw_bg.border_radius: 12.0}
            }
            stop_confirm_slot := View{
                width: Fill height: 44 flow: Overlay align: Align{x: 0.5 y: 0.5}
                RoundedView{width: Fill height: Fill draw_bg +: {color: #D1242F border_radius: 12.0 border_size: 0.0 border_color: #00000000}}
                stop_confirm_label := OcMedium{text: "Stop server" draw_text +: {color: #FFFFFF}}
                server_stop_confirm := OcHit{draw_bg.border_radius: 12.0}
            }
        }
    }
    // A Mac's alert carries the app's icon over what it asks (E7 1).
    let OcStopIcon = if desk {
        View{width: Fit height: Fit stop_icon := AppIcon{name: "octoscode" width: 64 height: 64}}
    } else {
        View{visible: false width: 0 height: 0}
    }
    // On a Mac, an alert: 260 points (`stop_frame`), the icon on top, the
    // question in bold (13 points) and its words (11) centred under it.
    mod.widgets.OcStopConfirm = OcSheetPanel{
        width: Fill height: Fit flow: Down spacing: by(10, 0) align: Align{x: 0.5}
        padding: Inset{left: by(24, 16) right: by(24, 16) top: by(26, 32) bottom: by(22, 16)}
        draw_bg +: {color: by(theme.color_bg_app, mac_surface) border_radius: by(16.0, 5.0) border_size: 1.0 border_color: theme.color_outset_1}
        OcStopIcon{}
        // A label's top margin moves its words twice the margin: half the kit's gaps.
        OcStrong{text: "Stop the Octos server?" margin: Inset{top: by(0, 5)} draw_text +: {text_style +: {font_size: by(13.5, 9.75)}}}
        OcLabel{
            width: Fill text: "All sessions on this computer stop.\nRunning turns are interrupted."
            align: Align{x: 0.5} margin: Inset{top: by(0, 2.5)}
            draw_text +: {text_style +: {font_size: by(10.5, 8.25) line_spacing: by(1.4, 1.25)}}
        }
        stop_error := OcLabel{
            width: Fill text: "Shutdown was not confirmed. Check the server before trying again."
            visible: false align: Align{x: 0.5} margin: Inset{top: by(0, 5)}
            draw_text +: {color: #(crate::chrome::ink("danger")) text_style +: {font_size: by(9.75, 8.25)}}
        }
        OcStopActions{}
    }
}

// ===================================================================== logic

/// The settings sections, in nav order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    General,
    Permissions,
    Model,
    /// A36 — Skills, the MCP status (and, after board 5, Memory) by a click.
    Capabilities,
    Sandbox,
    Connection,
    /// A9: the web's Browser preferences (Vim editing; Save).
    Preferences,
    About,
}

impl Section {
    pub const ALL: [Section; 8] = [
        Section::General,
        Section::Permissions,
        Section::Model,
        Section::Capabilities,
        Section::Sandbox,
        Section::Connection,
        Section::Preferences,
        Section::About,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Section::General => "General",
            Section::Permissions => "Permissions",
            Section::Model => "Model",
            Section::Capabilities => "Capabilities",
            Section::Sandbox => "Sandbox",
            Section::Connection => "Connection",
            Section::Preferences => "Preferences",
            Section::About => "About",
        }
    }

    /// The section's id suffix (`set_nav_<id>`, `set_rail_<id>`, `sec_<id>`).
    pub fn id(self) -> &'static str {
        match self {
            Section::General => "general",
            Section::Permissions => "permissions",
            Section::Model => "model",
            Section::Capabilities => "capabilities",
            Section::Sandbox => "sandbox",
            Section::Connection => "connection",
            Section::Preferences => "preferences",
            Section::About => "about",
        }
    }

    pub fn from_id(id: &str) -> Option<Section> {
        Section::ALL.into_iter().find(|s| s.id() == id)
    }
}

/// What the helpers below look a path up in: the module's root view, or
/// one of its containers (#21: `ChromeRuntime::sync` roots its lookups at
/// the container that holds them).
pub trait Find {
    fn find(&self, cx: &Cx, path: &[LiveId]) -> WidgetRef;
}

impl Find for View {
    fn find(&self, cx: &Cx, path: &[LiveId]) -> WidgetRef {
        self.widget(cx, path)
    }
}

impl Find for WidgetRef {
    fn find(&self, cx: &Cx, path: &[LiveId]) -> WidgetRef {
        self.widget(cx, path)
    }
}

/// Set a widget's visibility by a path.
pub fn show<W: Find>(cx: &mut Cx, root: &W, path: &[LiveId], on: bool) {
    root.find(cx, path).set_visible(cx, on);
}

/// Set a label's text by a path.
pub fn text<W: Find>(cx: &mut Cx, root: &W, path: &[LiveId], value: &str) {
    root.find(cx, path).set_text(cx, value);
}

/// Flip a toggle's four layers.
pub fn set_toggle<W: Find>(cx: &mut Cx, root: &W, toggle: LiveId, on: bool) {
    show(cx, root, &[toggle, live_id!(tg_on)], on);
    show(cx, root, &[toggle, live_id!(tg_off)], !on);
    show(cx, root, &[toggle, live_id!(tg_knob_on)], on);
    show(cx, root, &[toggle, live_id!(tg_knob_off)], !on);
}

/// What the Desktop notifications row shows for the attention settings
/// (GeneralSettingsContent.tsx:213-247): the toggle (pressed = enabled)
/// unless the request is pending ("Enabling…", :239-243) or this process
/// cannot post notices at all (the web's disabled button, :236); the
/// message as status, or as an alert when it is an error (:225).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotifyRow {
    pub toggle: Option<bool>,
    pub state: &'static str,
    pub message: String,
    pub alert: bool,
}

pub fn notify_row(s: &crate::attention::AttentionSettings) -> NotifyRow {
    let state = if s.pending {
        "Enabling…"
    } else if !s.available {
        "Unavailable"
    } else {
        ""
    };
    NotifyRow {
        toggle: state.is_empty().then_some(s.enabled),
        state,
        message: s.message.clone(),
        alert: s.error,
    }
}

pub fn sync_notify_row<W: Find>(cx: &mut Cx, view: &W, s: &crate::attention::AttentionSettings) {
    let row = notify_row(s);
    show(cx, view, ids!(tg_notify), row.toggle.is_some());
    set_toggle(cx, view, live_id!(tg_notify), row.toggle == Some(true));
    // A desktop doesn't list what this process can't do.
    let unavailable = crate::desk::active() && !s.available;
    show(cx, view, ids!(notify_row), !unavailable);
    if unavailable {
        show(cx, view, ids!(set_server_rule), false);
    }
    show(cx, view, ids!(prefs_help), !crate::desk::active());
    show(cx, view, ids!(notify_state), !row.state.is_empty());
    text(cx, view, ids!(notify_state), tr(row.state));
    show(cx, view, ids!(notify_help), !row.alert);
    show(cx, view, ids!(notify_alert), row.alert);
    text(cx, view, if row.alert { ids!(notify_alert) } else { ids!(notify_help) }, tr(&row.message));
}

/// Flip a radio's two layers.
pub fn set_radio<W: Find>(cx: &mut Cx, root: &W, radio: LiveId, on: bool) {
    show(cx, root, &[radio, live_id!(rd_on)], on);
    show(cx, root, &[radio, live_id!(rd_off)], !on);
}

/// Label + select a segment of a segmented control.
pub fn set_segment<W: Find>(cx: &mut Cx, root: &W, seg: LiveId, label: &str, on: bool) {
    let label = crate::desk::title(label);
    let label: &str = &label;
    text(cx, root, &[seg, live_id!(sg_text_on)], label);
    text(cx, root, &[seg, live_id!(sg_text_off)], label);
    show(cx, root, &[seg, live_id!(sg_pill)], on);
    show(cx, root, &[seg, live_id!(sg_text_on)], on);
    show(cx, root, &[seg, live_id!(sg_text_off)], !on);
}

/// Whether a path's button was clicked.
pub fn clicked<W: Widget>(cx: &mut Cx, root: &W, path: &[LiveId], actions: &Actions) -> bool {
    let button = root.button(cx, path);
    let hit = button.clicked(actions);
    // What that click opens covers the hit, and a covered hit hears no
    // hover-out: on a Mac it must not stay lit behind a sheet.
    if hit && crate::desk::active() {
        button.reset_hover(cx);
    }
    hit
}

/// The compact layout's threshold (the web's `(max-width: 760px)`,
/// use-compact-layout.ts:3).
pub const COMPACT_MAX: f64 = 760.0;

/// The compact threshold of the running look: a desktop window keeps its
/// sidebar well below the phone's breakpoint.
pub fn compact_max() -> f64 {
    crate::conv_layout::breakpoint()
}

/// The session title's least width beside the header's tabs and actions.
pub const HEADER_TITLE_MIN: f64 = 140.0;

/// The header's right-hand actions (`hd_actions`): the room they reserve over
/// the title row (`hd_left`'s right padding — the two rows overlay), and
/// whether the pills keep their labels. The labels need the session title
/// [`HEADER_TITLE_MIN`], the view tabs and the labelled pills side by side;
/// below that the pills go icon-only, the phone header's rule, so they never
/// cover the tabs. A desktop pane gets that narrow when the resizable sidebar
/// (PR #1) is widened — judged at a 469 px pane: "Copy as Markdown" covered
/// "Trajectory" and the title was gone. `copy`: the copy pill's label when it
/// shows, and whether its phase is not idle (that short word — "Copied",
/// "Copy failed" — stays beside the icon: the click's only feedback).
const DESK_COPY_LABEL_W: f64 = 136.0;

pub fn header_actions_fit(pane_w: f64, compact: bool, copy: Option<(&str, bool)>, tabs: bool) -> (f64, bool) {
    use crate::screens::board3::ui::{text_w, Face};
    // A pill: padding 10 + the 14 px icon + padding 12, then 6 + its label.
    // `hd_actions`: 8 between pills, 16 at the right edge, + 8 to the title row.
    // A desktop's tools: padding 8 + the 16 px icon + padding 8, then 5 + the
    // label; 2 between tools, 10 at the edge, + 8 to the title row.
    let (pill_icon, label_gap, spacing, edge) = crate::desk::by((36.0, 6.0, 8.0, 24.0), (32.0, 5.0, 2.0, 18.0));
    let label = |s: &str| (text_w(s, 13.0, Face::Regular) * 1.06 + 4.0).ceil();
    let pill = |text: Option<&str>| pill_icon + text.map_or(0.0, |t| label_gap + label(t));
    let reserve = |labelled: bool| {
        let mut w = pill(labelled.then(|| tr("Changes"))) + spacing + pill((labelled && !crate::desk::active()).then(|| tr("Settings")));
        if let Some((text, busy)) = copy {
            // A desktop's label holds one width (`hd_copy_label`), so the
            // short word never moves the tabs under the tool.
            w += spacing
                + if crate::desk::active() && (labelled || busy) {
                    pill_icon + label_gap + DESK_COPY_LABEL_W
                } else {
                    pill((labelled || busy).then_some(text))
                };
        }
        w + edge
    };
    let tabs_w = if tabs { header_tabs_w(false) } else { 0.0 };
    let labelled = !compact && pane_w >= 12.0 + HEADER_TITLE_MIN + tabs_w + reserve(true);
    (reserve(labelled).ceil(), labelled)
}

/// The view tabs' width ("Chat | Trajectory"): 10 px padding beside labelled
/// pills, the phone's 4 px once the pills go icon-only (the tabs' padding
/// gives way before the session title does).
pub fn header_tabs_w(narrow: bool) -> f64 {
    use crate::screens::board3::ui::{text_w, Face};
    let label = |s: &str| (text_w(s, 13.0, Face::Regular) * 1.06 + 4.0).ceil();
    let pad = if narrow { 4.0 } else { 10.0 };
    // A desktop's segmented track adds its 2 px inset on each side.
    2.0 * 2.0 * pad + 2.0 + crate::desk::by(0.0, 4.0) + label(tr("Chat")) + label(tr("Trajectory"))
}

/// Whether a screen name docks into `screen_dock` (#D2a's root cause: the
/// mount arm and the dock's visibility must agree — one predicate). The
/// setup trio mounts through the first-run path, never the dock.
pub fn screen_dockable(name: &str) -> bool {
    !name.trim().is_empty() && !matches!(name, "connect" | "connect_failed" | "onboarding")
}

/// Per-view chrome runtime state (not protocol state).
#[derive(Default)]
pub struct ChromeRuntime {
    /// The compact (< 760 px) layout is active.
    pub compact: bool,
    /// The module root's origin in window coordinates (instrument rects and
    /// item rects are window coordinates; overlay margins are module-local).
    pub origin: (f64, f64),
    /// The open workspace menu's anchor, module-local (x, y): the "⋯"
    /// button's right edge and bottom.
    pub menu_anchor: Option<(f64, f64)>,
    /// That "⋯" button's leading edge, module-local: a Mac's pull-down hangs
    /// from it.
    pub menu_anchor_left: f64,
    /// The open chat context menu's anchor, module-local (x, y): the press.
    pub chat_menu_at: Option<(f64, f64)>,
    /// The geometry key last applied (frame margins, drawer width) — the
    /// runtime script-apply runs only when it changes.
    pub applied: String,
    /// The segment words their widths were fitted to (a desktop's only).
    pub seg_words: String,
    /// A screen docked IN-APP (e.g. the folder browser from + Add
    /// workspace); `OCTOSCODE_SCREEN` stays the dev override.
    pub docked: Option<String>,
    /// The session whose driver record was last read (board 12's probe).
    pub driver_probe: Option<String>,
    /// The profile's model list was requested for this connection.
    pub models_requested: bool,
    /// The session it was last requested for: opening another empties it.
    pub models_session: Option<String>,
    /// The open (`Conversation::generation`) it was last requested after: a
    /// desktop's list follows each open, this session's again included.
    pub models_generation: u64,
    /// A19b — the active Session's history is still loading or could not be
    /// read (`flow::History`): its conversation is not a New chat's, so the
    /// "New chat defaults" strip stays off.
    pub history_unsettled: bool,
    /// A desktop's open chat has no rows yet, a first turn's included.
    pub no_rows: bool,
    /// A desktop's chat with nothing in it has nothing to copy or review.
    pub toolbar_off: bool,
    /// A24 — the static shell's English sources, re-texted on a language
    /// switch (`i18n::tree`).
    pub texts: crate::i18n::tree::StaticTexts,
}

/// A24 — the NAMED shell labels whose DSL text is static copy (code never
/// sets them); anonymous labels are static by construction.
pub fn static_named() -> [LiveId; 9] {
    [
        // The Settings nav cells' labels (`OcNavCell{… nv_label +: {text: …}}`).
        live_id!(nv_label),
        live_id!(hd_tab_chat_on),
        live_id!(hd_tab_chat_off),
        live_id!(hd_tab_traj_on),
        live_id!(hd_tab_traj_off),
        live_id!(hd_review_label),
        live_id!(hd_settings_label),
        live_id!(fleet_nav_label),
        live_id!(history_nav_label),
    ]
}

/// What the chrome's clicks ask the host to perform.
#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    /// Route an action id through `perform_action` (the one-owner tables).
    Action(&'static str, usize),
    /// Open the workspace menu of group `index`, anchored at `rect`.
    Menu(usize, Rect),
    /// The search field's live text changed.
    Query(String),
    /// Commit the rename form.
    RenameCommit(String),
    /// Open the context menu of the chat at store `index`, at the press
    /// (window coordinates).
    ChatMenu(usize, (f64, f64)),
    /// Commit the chat rename field.
    RenameChat(String),
    /// Close the settings surface.
    CloseSettings,
    /// Open the settings surface.
    OpenSettings,
    /// Toggle the review sheet.
    ToggleReview,
    /// Close the workspace menu (click outside).
    CloseMenu,
    /// A desktop's sort pop-up: this order.
    Sort(crate::screens::sidebar::Sort),
    /// Close the in-app docked screen.
    CloseDock,
}

impl ChromeRuntime {
    /// Collect every chrome click in this `Actions` batch (the header, the
    /// sidebar body/foot/tree, the drawer, the workspace menu, Settings and
    /// the Stop dialog). The host performs the intents in order.
    pub fn clicks(
        &mut self,
        cx: &mut Cx,
        view: &View,
        store: &octoscode_store::Store,
        settings_open: bool,
        actions: &Actions,
    ) -> Vec<Intent> {
        use crate::screens::{settings, sidebar};
        let mut out = Vec::new();
        let c = |cx: &mut Cx, id: LiveId| clicked(cx, view, &[id], actions);
        // Each surface's clicks count only while that surface is open: a
        // hidden Button still receives MouseUp here (`requires_visibility`
        // covers MouseDown/Move only), so an ungated check let the closed
        // Stop dialog's backdrop "click" again on the next press. A modal
        // surface also swallows everything under it (top-most first).
        let sb = sidebar::snapshot();
        // A chat rename's field, read before any surface's branch below: a
        // keystroke or its losing the keys is never dropped behind one.
        if sb.renaming_chat.is_some() {
            let list = view.portal_list(cx, ids!(thread_list));
            out.extend(rename_field_intent(cx, &list, actions));
        }
        if settings::snapshot().stop_pending {
            // The Stop dialog: ONLY server_stop_confirm sends; Cancel and the
            // backdrop close it with no RPC.
            if c(cx, live_id!(server_stop_cancel)) || c(cx, live_id!(stop_backdrop)) {
                out.push(Intent::Action("server.stop.cancel", 0));
            }
            if c(cx, live_id!(server_stop_confirm)) {
                out.push(Intent::Action("server.stop.confirm", 0));
            }
            return out;
        }
        // (A chat menu that offers nothing any more is not drawn, so it
        // holds no clicks either.)
        let chat_menu = sidebar::chat_menu(store);
        let sort_open = sidebar::sort_menu_open();
        if sb.menu_for.is_some() || sb.renaming.is_some() || chat_menu.is_some() || sort_open {
            if sort_open {
                use sidebar::Sort;
                for (hit, sort) in [
                    (live_id!(sb_sort_recent), Sort::Recent),
                    (live_id!(sb_sort_oldest), Sort::Oldest),
                    (live_id!(sb_sort_fixed), Sort::Fixed),
                ] {
                    if c(cx, hit) {
                        out.push(Intent::Sort(sort));
                    }
                }
            }
            // A long press outside the open menu (a right-click is
            // `secondary_press`'s): on a chat row it opens that row's menu
            // there, anywhere else it closes the menu; on the menu itself it
            // does nothing.
            if sb.renaming.is_none() {
                let shown = if chat_menu.is_some() {
                    ids!(sb_chat_menu)
                } else if sort_open {
                    ids!(sb_sort_menu)
                } else {
                    ids!(sb_menu)
                };
                let menu = view.widget(cx, shown).area().rect(cx);
                let list = view.portal_list(cx, ids!(thread_list));
                let row = sidebar_list_clicks(cx, &list, store, actions).into_iter().find_map(|click| match click {
                    TreeClick::ChatMenu(i, at) => Some((i, at)),
                    _ => None,
                });
                let elsewhere = row_menu_press(&view.view(cx, ids!(sb_menu_ctx)), actions);
                if let Some(intent) = open_menu_press(menu, row, elsewhere) {
                    out.push(intent);
                    return out;
                }
            }
            if let Some(m) = chat_menu {
                if m.rename && c(cx, live_id!(sb_chat_rename)) {
                    out.push(Intent::Action("session.rename", m.index));
                }
                // #18's own confirmation, in the row.
                if m.delete && c(cx, live_id!(sb_chat_delete)) {
                    out.push(Intent::Action("session.delete", m.index));
                }
            }
            if let Some((group, _)) = sidebar::menu_for() {
                if c(cx, live_id!(sb_menu_new)) {
                    out.push(Intent::Action("workspace.new_chat_here", group));
                }
                if c(cx, live_id!(sb_menu_rename)) {
                    out.push(Intent::Action("workspace.rename", group));
                }
                if c(cx, live_id!(sb_menu_remove)) {
                    out.push(Intent::Action("workspace.remove", group));
                }
            }
            if c(cx, live_id!(sb_rename_save)) {
                out.push(Intent::RenameCommit(view.text_input(cx, ids!(sb_rename_input)).text()));
            }
            if let Some((t, _)) = view.text_input(cx, ids!(sb_rename_input)).returned(actions) {
                out.push(Intent::RenameCommit(t));
            }
            if c(cx, live_id!(sb_rename_cancel)) {
                out.push(Intent::Action("workspace.rename.cancel", 0));
            }
            if out.is_empty() && c(cx, live_id!(sb_menu_dismiss)) {
                if crate::desk::active() && sb.renaming.is_some() {
                    // A Mac's rename in place ends on a press elsewhere with what was typed (E7 6).
                    out.push(Intent::RenameCommit(view.text_input(cx, ids!(sb_rename_input)).text()));
                } else {
                    out.push(Intent::CloseMenu);
                }
            }
            return out;
        }
        if settings_open {
            if c(cx, live_id!(settings_close)) || c(cx, live_id!(set_back)) || c(cx, live_id!(settings_backdrop)) {
                out.push(Intent::CloseSettings);
            }
            for s in Section::ALL {
                let nav = LiveId::from_str(&format!("set_nav_{}", s.id()));
                let rail = LiveId::from_str(&format!("set_rail_{}", s.id()));
                if clicked(cx, view, &[nav, live_id!(nv_hit)], actions)
                    || clicked(cx, view, &[rail, live_id!(rl_hit)], actions)
                {
                    out.push(Intent::Action(section_action(s), 0));
                }
            }
            if toggle_hit(cx, view, live_id!(tg_notify), actions) {
                out.push(Intent::Action("notifications_toggle.toggle", 0));
            }
            if c(cx, live_id!(server_stop_request)) {
                out.push(Intent::Action("server.stop.request", 0));
            }
            if c(cx, live_id!(perm_ask)) {
                out.push(Intent::Action("perm_ask.select", 0));
            }
            if c(cx, live_id!(perm_workspace)) {
                out.push(Intent::Action("perm_workspace.select", 0));
            }
            if c(cx, live_id!(perm_full)) {
                out.push(Intent::Action("perm_full.select", 0));
            }
            if c(cx, live_id!(settings_advanced)) {
                out.push(Intent::Action("settings.advanced", 0));
            }
            if segment_hit(cx, view, live_id!(th_off), actions) {
                out.push(Intent::Action("settings.thinking.off", 0));
            }
            if segment_hit(cx, view, live_id!(th_on), actions) {
                out.push(Intent::Action("settings.thinking.on", 0));
            }
            if segment_hit(cx, view, live_id!(th_high), actions) {
                out.push(Intent::Action("settings.thinking.high", 0));
            }
            if toggle_hit(cx, view, live_id!(tg_sb_write), actions) {
                out.push(Intent::Action("sandbox_write.toggle", 0));
            }
            if toggle_hit(cx, view, live_id!(tg_sb_network), actions) {
                out.push(Intent::Action("sandbox_network.toggle", 0));
            }
            if toggle_hit(cx, view, live_id!(tg_sb_read), actions) {
                out.push(Intent::Action("sandbox_read_outside.toggle", 0));
            }
            // The model row selects the next configured model (the web's
            // model select, a `profile/llm/select` write).
            // A Mac's pop-up button opens its menu instead.
            if clicked(cx, view, &[live_id!(set_model), live_id!(vb_hit)], actions) {
                out.push(Intent::Action(if crate::desk::active() { "settings.model.menu" } else { "settings.model.next" }, 0));
            }
            // A5: "Manage models…" opens the Models dialog over Settings.
            if c(cx, live_id!(set_models_manage)) {
                out.push(Intent::Action("dialog.open.models", 0));
            }
            // A36: Settings > Capabilities - each row's "Open" opens its
            // existing surface over Settings (Skills, the MCP status).
            for row in settings::CAPABILITY_ROWS {
                if c(cx, LiveId::from_str(row.hit)) {
                    out.push(Intent::Action(row.action, 0));
                }
            }
            // A24: Preferences - Language (English | 简体中文).
            if segment_hit(cx, view, live_id!(lang_en), actions) {
                out.push(Intent::Action(crate::screens::a9_prefs::ACTION_LANG_EN, 0));
            }
            if segment_hit(cx, view, live_id!(lang_zh), actions) {
                out.push(Intent::Action(crate::screens::a9_prefs::ACTION_LANG_ZH, 0));
            }
            // A9: Preferences - Vim editing, Save.
            if toggle_hit(cx, view, live_id!(tg_vim), actions) {
                out.push(Intent::Action(crate::screens::a9_prefs::ACTION_VIM, 0));
            }
            if c(cx, live_id!(prefs_save)) {
                out.push(Intent::Action(crate::screens::a9_prefs::ACTION_SAVE, 0));
            }
            // A26 — a display palette row.
            for action in crate::screens::a9_prefs::PALETTE_ACTIONS {
                let id = action.trim_start_matches(crate::screens::a9_prefs::ACTION_PALETTE);
                let row = LiveId::from_str(&format!("pal_{id}"));
                if clicked(cx, view, &[row, live_id!(pl_hit)], actions) {
                    out.push(Intent::Action(action, 0));
                }
            }
            // A9: the Connection row's Disconnect / Forget server (each asks
            // first when work would be lost; screens::a9_settings).
            if c(cx, live_id!(settings_disconnect)) {
                out.push(Intent::Action(crate::screens::a9_settings::ACTION_DISCONNECT, 0));
            }
            if c(cx, live_id!(settings_forget)) {
                out.push(Intent::Action(crate::screens::a9_settings::ACTION_FORGET, 0));
            }
            // Settings is modal (the web's ModalSurface): nothing under it.
            return out;
        }
        // The in-app dock (the folder browser) sits over the base chrome.
        if self.docked.is_some() {
            if c(cx, live_id!(screen_dock_close)) {
                out.push(Intent::CloseDock);
            }
            return out;
        }
        // Header.
        if c(cx, live_id!(sidebar_toggle_hit)) {
            out.push(Intent::Action("drawer.open", 0));
        }
        if c(cx, live_id!(settings_open_hit)) {
            out.push(Intent::OpenSettings);
        }
        if c(cx, live_id!(review_open_hit)) && !self.toolbar_off {
            out.push(Intent::ToggleReview);
        }
        if c(cx, live_id!(copy_open_hit)) && !self.toolbar_off {
            out.push(Intent::Action(crate::screens::copy_button::ACTION, 0));
        }
        if c(cx, live_id!(hd_defaults_change)) {
            out.push(Intent::Action("settings.defaults.open", 0));
        }
        if c(cx, live_id!(hd_take_over)) {
            out.push(Intent::Action("session.take_over", 0));
        }
        // Drawer.
        if sb.drawer_open && (c(cx, live_id!(drawer_close)) || c(cx, live_id!(drawer_scrim_hit))) {
            out.push(Intent::Action("drawer.close", 0));
        }
        // Sidebar body.
        if c(cx, live_id!(sb_new_chat_hit)) {
            out.push(Intent::Action("new_chat", 0));
        }
        if let Some(q) = view.text_input(cx, ids!(sb_search)).changed(actions) {
            out.push(Intent::Query(q));
        }
        if c(cx, live_id!(sb_search_clear)) {
            out.push(Intent::Action("search.clear", 0));
        }
        if segment_hit(cx, view, live_id!(sb_seg_ws), actions) {
            out.push(Intent::Action("sidebar.mode.grouped", 0));
        }
        if segment_hit(cx, view, live_id!(sb_seg_all), actions) {
            out.push(Intent::Action("sidebar.mode.flat", 0));
        }
        if c(cx, live_id!(sb_sort)) {
            out.push(Intent::Action("sidebar.sort", 0));
        }
        if c(cx, live_id!(sb_add_hit)) {
            out.push(Intent::Action("workspace.add", 0));
        }
        // A26 — the footer's theme toggle and Settings (the web's order after
        // Fleet). A hidden Button still reports MouseUp, so they count only
        // while the sidebar is on screen (the column, or the open drawer).
        if !self.compact || sb.drawer_open {
            for entry in [FooterEntry::Theme, FooterEntry::Settings] {
                if c(cx, LiveId::from_str(entry.hit())) {
                    out.extend(footer_intents(entry, self.compact));
                }
            }
        }
        // The collapse toggle and the collapsed rail.
        if c(cx, live_id!(sidebar_collapse)) {
            out.push(Intent::Action("sidebar.collapse", 0));
        }
        if c(cx, live_id!(hd_expand_hit)) {
            out.push(Intent::Action("sidebar.expand", 0));
        }
        if sb.rail {
            let rail = |cx: &mut Cx, id: LiveId| clicked(cx, view, &[id, live_id!(rb_hit)], actions);
            if rail(cx, live_id!(rail_expand)) {
                out.push(Intent::Action("sidebar.expand", 0));
            }
            if rail(cx, live_id!(rail_new_chat)) {
                out.push(Intent::Action("new_chat", 0));
            }
            if rail(cx, live_id!(rail_search)) {
                out.push(Intent::Action("search.open", 0));
            }
            if rail(cx, live_id!(rail_add)) {
                out.push(Intent::Action("workspace.add", 0));
            }
        }
        let list = view.portal_list(cx, ids!(thread_list));
        for click in sidebar_list_clicks(cx, &list, store, actions) {
            out.push(match click {
                TreeClick::Action(a, i) => Intent::Action(a, i),
                TreeClick::Menu(i, r) => Intent::Menu(i, r),
                TreeClick::ChatMenu(i, at) => Intent::ChatMenu(i, at),
            });
        }
        out
    }

    /// Move the chrome state onto the view: layout seats (desktop column vs
    /// phone drawer), the header, the sidebar controls, the Settings surface
    /// and the Stop dialog. `window_w`/`window_h` are the module's size.
    #[allow(clippy::too_many_arguments)]
    pub fn sync(
        &mut self,
        cx: &mut Cx,
        view: &View,
        store: &octoscode_store::Store,
        live: bool,
        settings_open: bool,
        window_w: f64,
        window_h: f64,
    ) {
        use crate::screens::{settings, sidebar};
        let compact = window_w > 0.0 && window_w < compact_max();
        self.compact = compact;
        let sb = sidebar::snapshot();
        let st = settings::snapshot();
        // #21: the lookups below are rooted at the container that holds
        // them, not at the module root. A remount in the conversation column
        // (the composer, its seats) drops the path cache of every ancestor
        // of what it replaced, the root's included, and each of ~200 root
        // lookups then walked the whole tree (~900 nodes) again: 220k nodes,
        // ~35 ms per Signal. None of these containers is such an ancestor,
        // so their caches outlive the remount and only the five lookups that
        // find them walk.
        let header = view.widget(cx, ids!(oc_header));
        let side = view.widget(cx, ids!(sidebar_dock));
        let menu_dock = view.widget(cx, ids!(sb_menu_dock));
        let panel = view.widget(cx, ids!(settings_drawer));
        let stop = view.widget(cx, ids!(stop_dock));

        // ---- seats: the sidebar column (desktop) or drawer (compact).
        let drawer = compact && sb.drawer_open && live;
        // A desktop's collapsed sidebar leaves no column at all.
        let no_sidebar = crate::desk::active() && sb.rail && !compact;
        show(cx, view, ids!(sidebar_spacer), !compact && !no_sidebar);
        side.set_visible(cx, live && (!compact || drawer) && !no_sidebar);
        show(cx, &header, ids!(hd_expand), live && no_sidebar);
        show(cx, view, ids!(drawer_scrim), drawer);
        show(cx, &side, ids!(drawer_close_slot), drawer);
        show(cx, &header, ids!(hd_menu), compact);
        // The drawer is min(320, w - 48) wide (NavigationSurface.module.css
        // .drawer); the desktop column is resizable, its collapsed rail 56.
        let rail = sb.rail && !compact;
        let sidebar_w = if compact {
            (window_w - 48.0).min(320.0).max(240.0)
        } else if rail {
            crate::desk::by(56.0, 0.0)
        } else {
            sidebar::bounded_width(sb.width, window_w.max(compact_max()))
        };
        show(cx, view, ids!(sidebar_resize), live && !compact && !rail && !settings_open);
        show(cx, &side, ids!(oc_sidebar_rail), rail);
        show(cx, &side, ids!(oc_sidebar_body), !rail);
        show(cx, &side, ids!(oc_sidebar_foot), !rail);
        show(cx, &side, ids!(sidebar_header), !rail);
        // Visibility survives a host style reapply, so explicitly follow the
        // current style when a phone becomes a Mac window and vice versa.
        show(cx, &side, ids!(sidebar_brand_icon), !crate::desk::active());
        show(cx, &side, ids!(sidebar_brand_name), !crate::desk::active());
        // The collapsed rail keeps the Fleet entry as its icon only; the web
        // drops the label (ProductSidebar.tsx:980). Left in, it clipped to 3 px.
        show(cx, &side, ids!(fleet_nav_label), !rail);
        show(cx, &side, ids!(fleet_nav_sel), !rail && crate::desk::fleet_is_selected());
        show(cx, &side, ids!(fleet_nav), !crate::desk::hosted());
        show(cx, &side, ids!(history_nav_label), !rail);
        // A26 — the footer's theme toggle and Settings: icons only in the
        // rail too (ProductSidebar.tsx:995/1015); the toggle's icon and label
        // follow the appearance preference (System / Light / Dark).
        for entry in [FooterEntry::Theme, FooterEntry::Settings] {
            show(cx, &side, &[LiveId::from_str(entry.label())], !rail);
        }
        {
            let pref = crate::screens::theme::selection();
            let on = footer_theme_icon(&pref);
            for layer in ["sb_theme_ic_system", "sb_theme_ic_light", "sb_theme_ic_dark"] {
                show(cx, &side, &[LiveId::from_str(layer)], layer == on);
            }
            // A24: the footer's words in the current language ("System" is
            // the theme's 跟随系统 here, `i18n::tr_ctx`).
            text(cx, &side, ids!(sb_theme_label), crate::i18n::tr_ctx("theme", theme_label(&pref)));
            text(cx, &side, ids!(sb_settings_label), &crate::desk::title(tr(a26_copy::SETTINGS)));
            // Preferences holds the same choice: a desktop's sidebar keeps its room.
            if crate::desk::active() {
                show(cx, &side, ids!(sb_theme), false);
            }
        }
        show(cx, &side, ids!(sidebar_collapse_slot), !compact && !rail);
        if crate::screens::sidebar::take_focus_search() {
            side.widget(cx, ids!(sb_search)).set_key_focus(cx);
        }
        // Settings: the centred dialog on desktop, a full sheet on compact.
        let (frame_margin, max_w, max_h, radius) = if crate::desk::active() {
            // A Mac sheet: its own size, a window's corner, not a page, hanging
            // from the foot of the toolbar.
            let side = if compact { 12.0 } else { 24.0 };
            (Inset { left: side, right: side, top: crate::desk::bar_h(), bottom: 16.0 }, 640.0, crate::desk::sheet_room(window_h).clamp(320.0, 500.0), 5.0)
        } else if compact {
            (Inset { left: 0.0, right: 0.0, top: 0.0, bottom: 0.0 }, window_w.max(1.0), window_h.max(1.0), 1.0)
        } else {
            (Inset { left: 24.0, right: 24.0, top: 24.0, bottom: 24.0 }, 800.0, (window_h - 48.0).clamp(320.0, 800.0), 16.0)
        };
        let copy_offered = crate::screens::copy_button::offered(store, compact);
        // The header actions fit the MEASURED conversation pane (the
        // resizable sidebar narrows it on a desktop window).
        let copy_phase = copy_offered
            .then(|| crate::screens::copy_button::phase(&store.active_session().unwrap_or_default()));
        let copy_pill = copy_phase.map(|p| (tr(p.label()), p != crate::screens::copy_button::Phase::Idle));
        let tabs_shown = header.widget(cx, ids!(hd_tabs)).visible();
        let (left_pad, labelled) =
            header_actions_fit(crate::conv_layout::current().pane_w, compact, copy_pill, tabs_shown);
        // What lies left of the toolbar: the lights take their room where no
        // sidebar holds them.
        let bar_lead = if !crate::desk::active() {
            12.0
        } else if compact || no_sidebar {
            crate::desk::bar_lead(0.0)
        } else {
            crate::desk::bar_lead(sidebar_w + 1.0)
        };
        show(cx, view, ids!(rail_cap), live && rail && crate::desk::unified() && !no_sidebar);
        let key = format!("{sidebar_w}|{}|{}|{max_w}|{max_h}|{compact}|{copy_offered}|{left_pad}|{bar_lead}", frame_margin.left, frame_margin.top);
        if self.applied != key {
            self.applied = key;
            let mut col = side.widget(cx, ids!(threads_column));
            script_apply_eval!(cx, col, { width: #(sidebar_w) });
            // A26 — the footer rows (Fleet, the theme toggle, Settings): in
            // the collapsed rail their icons sit on the rail buttons' centre
            // line (`.collapsed .settings { justify-content: center }`).
            let row_pad = Inset { left: footer_row_inset(rail), right: 0.0, top: 0.0, bottom: 0.0 };
            for row in ["fleet_nav_row", "sb_theme_row", "sb_settings_row"] {
                let mut r = side.widget(cx, &[LiveId::from_str(row)]);
                script_apply_eval!(cx, r, { padding: #(row_pad) });
            }
            // The desktop spacer reserves the column + its 1 px rule.
            let spacer_w = sidebar_w + 1.0;
            let mut spacer = view.widget(cx, ids!(sidebar_spacer));
            script_apply_eval!(cx, spacer, { width: #(spacer_w) });
            let mut grip = view.widget(cx, ids!(sidebar_resize));
            let grip_margin = Inset { left: sidebar_w - 3.0, ..Default::default() };
            script_apply_eval!(cx, grip, { margin: #(grip_margin) });
            let mut frame = view.widget(cx, ids!(settings_frame));
            script_apply_eval!(cx, frame, {
                margin: #(frame_margin)
                max_width: #(max_w)
                max_height: #(max_h)
            });
            let mut panel = panel.clone();
            script_apply_eval!(cx, panel, { draw_bg +: { border_radius: #(radius) } });
            // Judge fix: on the phone shells a TextInput draws at the touch
            // height (44 px), so inside the desktop's 34 px box its bottom
            // border was clipped (phone drawer capture). Compact gets a 44 px
            // field: a proper touch target, fully drawn.
            let search_h = if crate::desk::active() {
                28.0
            } else if compact {
                44.0
            } else {
                34.0
            };
            let mut search = side.widget(cx, ids!(sb_search_box));
            script_apply_eval!(cx, search, { height: #(search_h) });
            // The header actions' reserve (`header_actions_fit`): labelled
            // pills when the pane holds them beside the tabs and the title,
            // icon-only otherwise (always on compact).
            let mut left = header.widget(cx, ids!(hd_left));
            let pad = Inset { left: bar_lead, right: left_pad, top: 0.0, bottom: 0.0 };
            script_apply_eval!(cx, left, { padding: #(pad) });
            // A13 — the web's phone header (`AppProduct.module.css`, max-width
            // 400px: `.conversationTabs button { padding: 0 4px }`): the tabs'
            // padding gives way before the session title does (measured at
            // 360 px: the title had 63 px, "Why do..").
            let (tab, bar) = if compact || !labelled { (4.0, 3.0) } else { (10.0, 9.0) };
            let tab = Inset { left: tab, right: tab, top: 0.0, bottom: 0.0 };
            let bar = Inset { left: bar, right: bar, top: 0.0, bottom: 0.0 };
            let mut v = header.widget(cx, ids!(hd_tab_chat_pad));
            script_apply_eval!(cx, v, { padding: #(tab) });
            let mut v = header.widget(cx, ids!(hd_tab_traj_pad));
            script_apply_eval!(cx, v, { padding: #(tab) });
            let mut v = header.widget(cx, ids!(hd_tab_chat_barpad));
            script_apply_eval!(cx, v, { padding: #(bar) });
            let mut v = header.widget(cx, ids!(hd_tab_traj_barpad));
            script_apply_eval!(cx, v, { padding: #(bar) });
        }
        show(cx, &header, ids!(hd_review_label), labelled);
        show(cx, &header, ids!(hd_settings_label), labelled && !crate::desk::active());
        // A8: the copy pill's phase label, keyed by the active Session — kept
        // beside the icon while a result shows (icon-only when idle and narrow).
        show(cx, &header, ids!(hd_copy), copy_offered);
        if let Some((label, busy)) = copy_pill {
            text(cx, &header, ids!(hd_copy_label), &crate::desk::title(label));
            show(cx, &header, ids!(hd_copy_label), labelled || busy);
        }

        // ---- header: the active session's title + its workspace path.
        let active = store.active_session();
        let session = active
            .as_deref()
            .and_then(|a| store.sessions().into_iter().find(|s| s.id == a));
        let title = session
            .as_ref()
            .map(|s| sidebar::title_for(store, s))
            .unwrap_or_else(|| tr("New chat").to_owned());
        let root = active
            .as_deref()
            .and_then(|a| store.domains.session.workspace_root(a))
            .or_else(|| std::env::var("OCTOS_WORKSPACE_CWD").ok())
            .unwrap_or_default();
        text(cx, &header, ids!(hd_title), &title);
        // n11o (E9 6): a Mac's toolbar names the workspace by its folder, as
        // Finder's and Xcode's windows do; Settings › General has the path.
        if crate::desk::active() {
            // n12g (E10 2): a renamed workspace is called by its new name here
            // too, as its sidebar group is.
            let name = sb.names.get(&root).cloned().unwrap_or_else(|| crate::desk::folder_name(&root));
            text(cx, &header, ids!(hd_path), &name);
        } else {
            text(cx, &header, ids!(hd_path), &root);
        }
        // An empty path line still takes its height and lifts a lone title
        // above the tabs' centre line; without a path the title centres.
        show(cx, &header, ids!(hd_path), !root.is_empty());
        // Board 10: the defaults strip shows above an EMPTY conversation —
        // a New chat's (A19b: not a Session whose history is still loading,
        // or could not be read: that one is not empty, its rows are coming).
        let empty = active
            .as_deref()
            .map(|a| store.domains.session.timeline.entries(a).is_empty())
            .unwrap_or(true)
            && !self.history_unsettled;
        // Nothing on screen, nothing to copy or review, whatever its history is doing.
        self.toolbar_off = crate::desk::active() && live && self.no_rows;
        show(cx, &header, ids!(hd_copy_veil), self.toolbar_off);
        show(cx, &header, ids!(hd_review_veil), self.toolbar_off);
        // A desktop's composer names the model and the permissions; Settings has the rest.
        let defaults_strip = live && empty && !crate::desk::active();
        show(cx, &header, ids!(hd_defaults), defaults_strip);
        if defaults_strip {
            // A13: on a phone the one line ends at a whole segment, then "…"
            // (the label's own ellipsis stays the safety net). The label's
            // width: the strip's insets (16 + 8), its spacing (8), Change (72).
            let line = settings::defaults_line(store);
            let line = if compact { fit_segments(&line, window_w - 104.0) } else { line };
            text(cx, &header, ids!(hd_defaults_text), &line);
        }
        // Board 12: held by another client.
        let held = held_by_other(store);
        show(cx, &header, ids!(hd_held), live && held.is_some());
        if let Some(who) = held {
            text(
                cx,
                &header,
                ids!(hd_held_text),
                // A24: the fallback holder name is copy (a driver id is data).
                &tr_with(
                    "This session is open in {who}. You can read along; take over to send.",
                    &[("who", if who == ANOTHER_CLIENT { tr(ANOTHER_CLIENT) } else { who.as_str() })],
                ),
            );
        }

        // ---- sidebar controls.
        let grouped = sb.mode == sidebar::Mode::Grouped;
        set_segment(cx, &side, live_id!(sb_seg_ws), tr("By workspace"), grouped);
        set_segment(cx, &side, live_id!(sb_seg_all), crate::i18n::tr_ctx("sidebar", "All"), !grouped);
        // A Mac's segments fit their words, in every language (the template's
        // widths are the English ones).
        if crate::desk::active() {
            use crate::screens::board3::ui::{text_w, Face};
            let face = |s: &str| (text_w(s, 12.0, Face::Regular) + 16.0).ceil().max(34.0);
            let all_word = crate::i18n::tr_ctx("sidebar", "All");
            let key = format!("{}|{}", tr("By workspace"), all_word);
            if self.seg_words != key {
                let (ws, all) = (face(tr("By workspace")), face(all_word));
                let mut seg = side.widget(cx, ids!(sb_seg_ws));
                script_apply_eval!(cx, seg, { width: #(ws) });
                let mut seg = side.widget(cx, ids!(sb_seg_all));
                script_apply_eval!(cx, seg, { width: #(all) });
                self.seg_words = key;
            }
        }
        text(cx, &side, ids!(sb_sort_label), tr(sb.sort.label()));
        show(cx, &side, ids!(sb_search_clear_row), !sb.query.is_empty());
        if sb.query.is_empty() {
            // `search.clear` emptied the state: empty the field too.
            let field = side.text_input(cx, ids!(sb_search));
            if !field.text().is_empty() {
                field.set_text(cx, "");
            }
        }
        // The workspace menu: anchored at the "⋯", the rename form in place.
        // A chat's context menu takes the same layer, at the press.
        let menu = sidebar::menu_for();
        let renaming = sidebar::renaming();
        let sort_open = sidebar::sort_menu_open();
        let chat_menu = sidebar::chat_menu(store);
        menu_dock.set_visible(cx, live && (menu.is_some() || renaming.is_some() || chat_menu.is_some() || sort_open));
        show(cx, &menu_dock, ids!(sb_menu), chat_menu.is_none() && (menu.is_some() || (renaming.is_some() && !crate::desk::active())));
        show(cx, &menu_dock, ids!(sb_chat_menu), chat_menu.is_some());
        show(cx, &menu_dock, ids!(sb_sort_menu), sort_open);
        show(cx, &side, ids!(sb_list_spinner), live && crate::flow::session_list_loading());
        if sort_open {
            use sidebar::Sort;
            show(cx, &menu_dock, ids!(sb_sort_recent_on), sb.sort == Sort::Recent);
            show(cx, &menu_dock, ids!(sb_sort_oldest_on), sb.sort == Sort::Oldest);
            show(cx, &menu_dock, ids!(sb_sort_fixed_on), sb.sort == Sort::Fixed);
            text(cx, &menu_dock, ids!(sb_sort_recent_word), tr(Sort::Recent.label()));
            text(cx, &menu_dock, ids!(sb_sort_oldest_word), tr(Sort::Oldest.label()));
            text(cx, &menu_dock, ids!(sb_sort_fixed_word), tr(Sort::Fixed.label()));
            // Under its control, its trailing edge on the control's.
            let r = side.widget(cx, ids!(sb_sort)).area().rect(cx);
            let (ox, oy) = self.origin;
            let at = if crate::desk::active() {
                // A Mac's pop-up (E7 2): the chosen order's row over the control,
                // its word over the control's (a row's word starts 29 points in:
                // the menu's 5, the row's 6, the tick's 14 and 4 after it).
                let k = match sb.sort {
                    Sort::Recent => 0.0,
                    Sort::Oldest => 1.0,
                    Sort::Fixed => 2.0,
                };
                let words = side.widget(cx, ids!(sb_sort_label)).area().rect(cx);
                let left = (words.pos.x - ox - 29.0).min((window_w - 132.0 - 8.0).max(8.0)).max(8.0);
                let top = (r.pos.y - oy + r.size.y / 2.0 - (5.0 + 24.0 * k + 12.0)).max(8.0);
                Inset { left, top, right: 0.0, bottom: 0.0 }
            } else {
                Inset { left: (r.pos.x - ox + r.size.x - 132.0).max(8.0), top: r.pos.y - oy + r.size.y + 2.0, right: 0.0, bottom: 0.0 }
            };
            let mut m = menu_dock.widget(cx, ids!(sb_sort_menu));
            script_apply_eval!(cx, m, { margin: #(at) });
        }
        show(cx, &menu_dock, ids!(sb_menu_items), renaming.is_none());
        show(cx, &menu_dock, ids!(sb_rename_form), renaming.is_some());
        // A Mac renames the row in place (E7 6): the field where the group's name is.
        if crate::desk::active() && renaming.is_some() {
            let group = renaming.as_ref().and_then(|key| sidebar::snapshot().last_groups.iter().position(|g| &g.key == key));
            if let Some(r) = group.and_then(group_name_rect) {
                let (ox, oy) = self.origin;
                // The name's own box, 4 points out at the leading edge (the
                // field's padding) so the words stay where they were.
                let at = Inset {
                    left: (r.pos.x - ox - 4.0).max(0.0),
                    top: (r.pos.y - oy + r.size.y / 2.0 - 11.0).max(0.0),
                    right: 0.0,
                    bottom: 0.0,
                };
                let w = (r.size.x + 4.0).min((window_w - at.left).max(40.0));
                let mut place = menu_dock.widget(cx, ids!(sb_rename_place));
                script_apply_eval!(cx, place, { margin: #(at) width: #(w) });
            }
        }
        if let Some((ax, ay)) = self.menu_anchor {
            // A Mac's pull-down (E7 2) hangs from its button's leading edge, out
            // over the content; the phone's lies along the sidebar.
            let lead = if crate::desk::active() { self.menu_anchor_left } else { ax - 200.0 };
            let (mx, my) = (lead.max(8.0).min((window_w - 208.0).max(8.0)), ay + 4.0);
            let mut m = menu_dock.widget(cx, ids!(sb_menu));
            let at = Inset { left: mx, top: my, right: 0.0, bottom: 0.0 };
            script_apply_eval!(cx, m, { margin: #(at) });
        }
        if let (Some(m), Some((px, py))) = (chat_menu, self.chat_menu_at) {
            show(cx, &menu_dock, ids!(sb_chat_rename_row), m.rename);
            show(cx, &menu_dock, ids!(sb_chat_delete_row), m.delete);
            // 168 wide, 34 a row + 8: kept inside the window.
            let h = 34.0 * (m.rename as u8 + m.delete as u8) as f64 + 8.0;
            let mx = px.min(window_w - 176.0).max(8.0);
            let my = py.min(window_h - h - 8.0).max(8.0);
            let mut c = menu_dock.widget(cx, ids!(sb_chat_menu));
            let at = Inset { left: mx, top: my, right: 0.0, bottom: 0.0 };
            script_apply_eval!(cx, c, { margin: #(at) });
        }

        // ---- Settings.
        let s_open = settings_open && live;
        for s in Section::ALL {
            let on = st.section == s;
            let nav = LiveId::from_str(&format!("set_nav_{}", s.id()));
            let rail = LiveId::from_str(&format!("set_rail_{}", s.id()));
            let sec = LiveId::from_str(&format!("sec_{}", s.id()));
            show(cx, &panel, &[nav, live_id!(nv_on)], on);
            show(cx, &panel, &[rail, live_id!(rl_on)], on);
            show(cx, &panel, &[rail, live_id!(rl_on_icon)], on);
            show(cx, &panel, &[rail, live_id!(rl_off_icon)], !on);
            show(cx, &panel, &[sec], on);
            // On the shell's own kernel there is nothing to connect or forget.
            let offered = !(crate::desk::hosted() && s == Section::Connection);
            show(cx, &panel, &[nav], offered);
            show(cx, &panel, &[rail], offered);
        }
        show(cx, &panel, ids!(set_provider_edit), !crate::desk::hosted());
        show(cx, &panel, ids!(set_provider_help), !crate::desk::hosted());
        show(cx, &panel, ids!(set_provider_hosted), crate::desk::hosted());
        show(cx, &panel, ids!(set_provider_open), crate::desk::hosted());
        show(cx, &panel, ids!(set_server_rule), !crate::desk::hosted());
        show(cx, &panel, ids!(set_server_row), !crate::desk::hosted());
        show(cx, &panel, ids!(set_about_rule), !crate::desk::hosted());
        show(cx, &panel, ids!(set_about_server_row), !crate::desk::hosted());
        // A Mac keeps a preference when it changes: there is no button, and words only if that fails.
        let prefs_failed = crate::screens::a9_prefs::snapshot().error.is_some();
        show(cx, &panel, ids!(set_footer), st.section == Section::Preferences && (!crate::desk::active() || prefs_failed));
        show(cx, &panel, ids!(set_nav), !compact);
        show(cx, &panel, ids!(set_rail), compact);
        show(cx, &panel, ids!(set_close_slot), !compact);
        show(cx, &panel, ids!(set_foot_row), !compact);
        text(cx, &panel, ids!(set_done_label), crate::i18n::tr_ctx("button", "Done"));
        show(cx, &panel, ids!(prefs_save_slot), st.section == Section::Preferences && !crate::desk::active());
        text(cx, &panel, ids!(set_title), tr(st.section.title()));
        // General.
        sync_notify_row(cx, &panel, &crate::attention::settings());
        let endpoint = server_label();
        // A9: the web's five connection states (a9_settings::status_of) with
        // the status dot; the origin on the right.
        {
            use crate::screens::a9_settings::{self as a9s, Dot};
            let status = a9s::status_of(&store.connection(), false);
            text(cx, &panel, ids!(set_server_status), tr(status.copy()));
            let dot = status.dot();
            show(cx, &panel, ids!(set_server_dot_ok), dot == Dot::Ok);
            show(cx, &panel, ids!(set_server_dot_busy), dot == Dot::Busy);
            show(cx, &panel, ids!(set_server_dot_err), dot == Dot::Err);
            show(cx, &panel, ids!(set_server_dot_idle), dot == Dot::Idle);
            text(cx, &panel, ids!(set_server_value), &server_word());
            let rows = a9s::info_rows(store, &store.domains.profile.current().unwrap_or_default());
            let ws = rows.iter().find(|r| r.title == "Current workspace");
            let profile = rows.iter().find(|r| r.title == "Profile");
            show(cx, &panel, ids!(set_ws_row), ws.is_some());
            if let Some(r) = ws {
                text(cx, &panel, ids!(set_ws_value), &r.value);
                // n11o (E9 6): under the person's home a Mac writes `~/…`.
                if crate::desk::active() {
                    text(cx, &panel, ids!(set_ws_path), &crate::desk::home_path(&r.description));
                } else {
                    text(cx, &panel, ids!(set_ws_path), &r.description);
                }
            }
            show(cx, &panel, ids!(set_profile_row), profile.is_some() && !crate::desk::hosted());
            if let Some(r) = profile {
                text(cx, &panel, ids!(set_profile_value), &r.value);
            }
        }
        show(cx, &panel, ids!(set_stop_row), settings::can_stop_server(store));
        // Permissions. A15: the radio the SERVER's selection matches (none
        // when it matches no preset, e.g. Write · Network allowed), and the
        // readback is what the server reports, not a preset's static copy.
        let preset = st.saving.or_else(|| settings::preset_of(store));
        set_radio(cx, &panel, live_id!(pm_ask_radio), preset == Some(settings::Preset::Ask));
        set_radio(cx, &panel, live_id!(pm_ws_radio), preset == Some(settings::Preset::Workspace));
        set_radio(cx, &panel, live_id!(pm_full_radio), preset == Some(settings::Preset::Full));
        text(cx, &panel, ids!(set_perm_readback), &settings::permission_readback(store));
        // A desktop's radios always say which is in use.
        let custom = settings::permission_summary(store).filter(|_| crate::desk::active() && preset.is_none());
        show(cx, &panel, ids!(perm_custom), custom.is_some());
        show(cx, &panel, ids!(set_perm_readback), custom.is_none());
        set_radio(cx, &panel, live_id!(pm_custom_radio), custom.is_some());
        if let Some(words) = custom {
            text(cx, &panel, ids!(perm_custom_help), &words);
        }
        let state_line = if st.saving.is_some() {
            Some(tr("Saving…").to_owned())
        } else {
            st.last_error.as_ref().map(|e| tr_with("Failed: {value0}", &[("value0", e)]))
        };
        show(cx, &panel, ids!(set_perm_state), state_line.is_some());
        if let Some(line) = state_line {
            text(cx, &panel, ids!(set_perm_state), &line);
        }
        // Model.
        text(cx, &panel, &[live_id!(set_model), live_id!(vb_text)], &settings::model_of(store));
        let thinking = settings::thinking_of(store);
        // A24: one control, one language — "Off" / "On" are native-supplement
        // entries, "High" the web's (关 | 开 | 高).
        set_segment(cx, &panel, live_id!(th_off), tr("Off"), thinking == settings::Thinking::Off);
        set_segment(cx, &panel, live_id!(th_on), tr("On"), thinking == settings::Thinking::On);
        set_segment(cx, &panel, live_id!(th_high), tr("High"), thinking == settings::Thinking::High);
        show(cx, &panel, ids!(set_models_row), crate::screens::dialog::advertises(store, "profile/llm/list"));
        // Capabilities (A36): the rows this server can serve.
        {
            let rows = settings::capability_rows(store);
            let on = |id: &str| rows.contains(&id);
            show(cx, &panel, ids!(set_cap_skills_row), on("skills"));
            show(cx, &panel, ids!(set_cap_mcp_row), on("mcp"));
            show(cx, &panel, ids!(set_cap_rule_mcp), on("skills") && on("mcp"));
            show(cx, &panel, ids!(set_cap_tools_row), on("tools"));
            show(cx, &panel, ids!(set_cap_rule_tools), on("tools") && (on("skills") || on("mcp")));
            // A36b — Memory, ruled off from whichever row stands above it.
            show(cx, &panel, ids!(set_cap_memory_row), on("memory"));
            show(cx, &panel, ids!(set_cap_rule_memory), on("memory") && (on("skills") || on("mcp") || on("tools")));
            show(cx, &panel, ids!(set_cap_none), rows.is_empty());
        }
        // Sandbox (new-chat defaults).
        set_toggle(cx, &panel, live_id!(tg_sb_write), st.sandbox.workspace_write);
        set_toggle(cx, &panel, live_id!(tg_sb_network), st.sandbox.network);
        set_toggle(cx, &panel, live_id!(tg_sb_read), st.sandbox.read_outside);
        // Connection / About. A Mac names the server as it names a computer; its
        // address is in This Device's Details, opened on purpose.
        text(
            cx,
            &panel,
            ids!(set_conn_value),
            &format!(
                "{} · {}",
                if crate::desk::active() { server_word() } else { endpoint },
                tr(crate::screens::a9_settings::status_of(&store.connection(), false).copy())
            ),
        );
        // A9: Preferences.
        {
            let prefs = crate::screens::a9_prefs::snapshot();
            // A24: the options are the web's own labels, never translated.
            let zh = prefs.current.language == "zh";
            set_segment(cx, &panel, live_id!(lang_en), "English", !zh);
            set_segment(cx, &panel, live_id!(lang_zh), "简体中文", zh);
            set_toggle(cx, &panel, live_id!(tg_vim), prefs.current.vim_mode);
            let status = if crate::desk::active() { prefs.error.unwrap_or("") } else { prefs.status() };
            text(cx, &panel, ids!(prefs_status), tr(status));
            show(cx, &panel, ids!(prefs_status), !crate::desk::active() || !status.is_empty());
            // A26 — the display palette: the chosen row's radio is on.
            text(cx, &panel, ids!(pal_title), tr(a26_copy::PALETTE_TITLE));
            text(cx, &panel, ids!(pal_help), &crate::desk::command(a26_copy::PALETTE_HELP, tr(a26_copy::PALETTE_HELP)));
            for id in crate::screens::a9_prefs::DISPLAY_THEMES {
                let row = LiveId::from_str(&format!("pal_{id}"));
                let on = prefs.current.theme == id;
                show(cx, &panel, &[row, live_id!(rd_on)], on);
                show(cx, &panel, &[row, live_id!(rd_off)], !on);
                text(cx, &panel, &[row, live_id!(pl_title)], crate::i18n::tr_ctx("theme", theme_label(id)));
            }
        }
        text(cx, &panel, ids!(set_about_version), &tr_with("Version {version}", &[("version", env!("CARGO_PKG_VERSION"))]));
        let methods = store.domains.config.supported_methods().len();
        text(
            cx,
            &panel,
            ids!(set_about_server),
            &if methods > 0 && !crate::desk::active() {
                tr_with("{server} · {methods} protocol methods advertised", &[("server", &server_label()), ("methods", &methods.to_string())])
            } else {
                server_word()
            },
        );
        let _ = s_open;

        // ---- the Stop dialog.
        stop.set_visible(cx, live && st.stop_pending);
        show(cx, &stop, ids!(stop_error), st.stop_failed);
        text(cx, &stop, ids!(stop_confirm_label), &crate::desk::title(tr(if st.stop_busy { "Stopping…" } else { "Stop server" })));

        // ---- A24: the static shell's copy in the current language (on the
        // first sync and after every switch; `i18n::tree`).
        let n = self.texts.sync(cx, view, &static_named());
        if n > 0 {
            makepad_widgets::log!(
                "[octoscode] a24 shell copy: {n} text(s) set ({}; {} source(s))",
                crate::i18n::language().code(),
                self.texts.sources()
            );
        }
    }
}

fn section_action(s: Section) -> &'static str {
    match s {
        Section::General => "settings.section.general",
        Section::Permissions => "settings.section.permissions",
        Section::Model => "settings.section.model",
        Section::Capabilities => "settings.section.capabilities",
        Section::Sandbox => "settings.section.sandbox",
        Section::Connection => "settings.section.connection",
        Section::Preferences => "settings.section.preferences",
        Section::About => "settings.section.about",
    }
}

fn segment_hit(cx: &mut Cx, view: &View, seg: LiveId, actions: &Actions) -> bool {
    clicked(cx, view, &[seg, live_id!(sg_hit)], actions)
}

fn toggle_hit(cx: &mut Cx, view: &View, toggle: LiveId, actions: &Actions) -> bool {
    clicked(cx, view, &[toggle, live_id!(tg_hit)], actions)
}

/// A13 — an `a · b · c` line cut at a whole segment so it fits `budget` px
/// (13 px Inter, the kit's advance estimate: it runs wide on ` · `), ending `· …`
/// when segments were dropped. The first segment always stays.
pub fn fit_segments(line: &str, budget: f64) -> String {
    use crate::screens::board3::ui::{text_w, Face};
    let parts: Vec<&str> = line.split(" · ").collect();
    let mut out = String::new();
    for (i, part) in parts.iter().enumerate() {
        let next = if out.is_empty() { (*part).to_owned() } else { format!("{out} · {part}") };
        let tail = if i + 1 < parts.len() { " · …" } else { "" };
        if !out.is_empty() && text_w(&format!("{next}{tail}"), 13.0, Face::Regular) > budget {
            return format!("{out} · …");
        }
        out = next;
    }
    out
}

/// The server origin the settings show (the web's `serverOrigin`): the
/// endpoint without a path, never a token.
pub fn server_label() -> String {
    let base = crate::screens::recents::endpoint();
    let trimmed = base
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_start_matches("ws://")
        .trim_start_matches("wss://");
    trimmed.split('/').next().unwrap_or(trimmed).to_owned()
}

/// What a Mac's General, Connection and About rows call the server: this Mac
/// when it runs here, else the computer's name (its host, without the port or
/// `.local`). The address itself is in This Device's Details.
fn server_word() -> String {
    let label = server_label();
    if crate::desk::active() {
        let host = match label.rsplit_once(':') {
            // An IPv6 address keeps its colons inside its brackets.
            Some((host, port)) if port.chars().all(|c| c.is_ascii_digit()) && !host.ends_with(':') => host,
            _ => label.as_str(),
        };
        if matches!(host, "127.0.0.1" | "localhost" | "[::1]") {
            return tr("This Mac").to_owned();
        }
        if !host.is_empty() {
            return host.strip_suffix(".local").unwrap_or(host).to_owned();
        }
    }
    label
}

/// The Theme row's value ("System" / "Dark" / "Light", the web's labels,
/// ProductSidebar.tsx:998-1001).
pub fn theme_label(pref: &str) -> &'static str {
    match pref {
        "dark" => "Dark",
        "light" => "Light",
        "codex" => "Codex",
        "claude" => "Claude",
        "slate" => "Slate",
        "solarized" => "Solarized",
        _ => "System",
    }
}

/// A26 — every new user-visible string of the three A26 rows, in one place
/// (A24 wraps them with `tr()` once its catalog lands).
pub mod a26_copy {
    /// The footer's Settings entry (ProductSidebar.tsx:1010-1015).
    pub const SETTINGS: &str = "Settings";
    /// Settings > Preferences: the single theme selector.
    pub const PALETTE_TITLE: &str = "Theme";
    /// The note under it (PreferencesDialog.tsx:71-75, native wording).
    pub const PALETTE_HELP: &str = "Choose System, Light, Dark, or a named dark theme. Save remembers your choice.";
}

/// A26 — the sidebar footer's entries after + Add workspace, in the web's
/// order (ProductSidebar.tsx:969-1016). Fleet is A4's row, routed by the
/// shell (`fleet_nav_hit`); Theme and Settings route here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FooterEntry {
    Fleet,
    Theme,
    Settings,
}

impl FooterEntry {
    pub const ALL: [FooterEntry; 3] = [FooterEntry::Fleet, FooterEntry::Theme, FooterEntry::Settings];

    /// The row's hit target id.
    pub fn hit(self) -> &'static str {
        match self {
            FooterEntry::Fleet => "fleet_nav_hit",
            FooterEntry::Theme => "sb_theme_hit",
            FooterEntry::Settings => "sb_settings_hit",
        }
    }

    /// The row's label id (hidden in the collapsed rail, ProductSidebar.tsx:
    /// 981/995/1015).
    pub fn label(self) -> &'static str {
        match self {
            FooterEntry::Fleet => "fleet_nav_label",
            FooterEntry::Theme => "sb_theme_label",
            FooterEntry::Settings => "sb_settings_label",
        }
    }
}

/// A26 — what a click on a footer entry asks the host to do (`App.tsx:
/// 2333-2343`): the theme shortcut opens the unified Preferences selector;
/// Settings opens the Settings surface, closing the phone drawer first
/// (`if (compact) setSidebarCollapsed(true)`). Fleet is the shell's
/// `fleet_nav_hit` arm (it opens the Fleet pane and closes the drawer).
pub fn footer_intents(entry: FooterEntry, compact: bool) -> Vec<Intent> {
    match entry {
        FooterEntry::Fleet => Vec::new(),
        FooterEntry::Theme if compact => vec![Intent::Action("drawer.close", 0), Intent::Action("settings.section.preferences", 0)],
        FooterEntry::Theme => vec![Intent::Action("settings.section.preferences", 0)],
        FooterEntry::Settings if compact => vec![Intent::Action("drawer.close", 0), Intent::OpenSettings],
        FooterEntry::Settings => vec![Intent::OpenSettings],
    }
}

/// A26 — the theme entry's icon for a preference (`ThemeIcon`, ui/ThemeIcon.tsx:
/// moon for dark, sun for light, the monitor for system): the id of the
/// layer the footer shows.
pub fn footer_theme_icon(pref: &str) -> &'static str {
    match pref {
        "dark" | "codex" | "claude" | "slate" | "solarized" => "sb_theme_ic_dark",
        "light" => "sb_theme_ic_light",
        _ => "sb_theme_ic_system",
    }
}

/// A26 — the left inset of a footer row: the column's 8 px, or, in the
/// collapsed rail, the inset that centres the 15 px icon in the rail's 36 px
/// content box (the rail buttons' own centre).
pub fn footer_row_inset(rail: bool) -> f64 {
    if rail {
        // A desktop's rail: 44 wide with 8 px insets, a 16 px icon.
        crate::desk::by((36.0 - 15.0) / 2.0, (28.0 - 16.0) / 2.0)
    } else {
        8.0
    }
}

/// Board 12's seam: who holds a session's driver seat when it is ANOTHER
/// client (the web's `seatHolderKind` = foreign, seat-holder.ts:18-29), by
/// session id, with the binding revision the take-over's CAS needs. Written by
/// the host's `session/driver/get` read; `OCTOSCODE_HELD_BY` is the capture
/// seed.
static HELD: std::sync::Mutex<Vec<(String, Holder)>> = std::sync::Mutex::new(Vec::new());

/// A foreign seat holder: its display label and the binding revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holder {
    pub label: String,
    pub revision: u64,
}

/// This client's stable driver id (the web's `stablePeerDriverId`:
/// `octoscode-native:<uuid>`, minted once per install) — the SAME id the
/// Fleet's seat, the session pane and the composer's handover present, so a
/// binding under it is always "this app" (`seatHolderKind` SELF).
pub fn native_driver_id() -> String {
    crate::screens::fleet_driver::driver_id()
}

/// Record (or clear, with `None`) the foreign holder of a session.
pub fn set_held(session: &str, holder: Option<Holder>) {
    let mut h = HELD.lock().unwrap();
    h.retain(|(s, _)| s != session);
    if let Some(who) = holder {
        h.push((session.to_owned(), who));
    }
}

/// The holder name when the binding carries no driver id (product copy).
pub const ANOTHER_CLIENT: &str = "another client";

/// Classify a `session/driver/get` result (the web's `seatHolderKind`,
/// seat-holder.ts:18-29; the wire per `parseSessionDriverGetResult`,
/// external-driver.ts:148-193): a foreign holder only when the mode is
/// `external` and the binding's `driver_id` is not ours.
pub fn foreign_holder(result: &serde_json::Value, own: &str) -> Option<Holder> {
    if result.get("mode").and_then(|v| v.as_str()) != Some("external") {
        return None;
    }
    let binding = result.get("binding");
    let driver = binding.and_then(|b| b.get("driver_id")).and_then(|v| v.as_str());
    if driver == Some(own) {
        return None;
    }
    Some(Holder {
        label: driver
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(ANOTHER_CLIENT)
            .to_owned(),
        revision: binding
            .and_then(|b| b.get("revision"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
    })
}

/// The `session/driver/acquire` params for "Take over" (the web's exact
/// snake_case wire, external-driver.ts:749-755): CAS on the revision the last
/// read reported, a 60 s lease.
pub fn take_over_params(session: &str) -> serde_json::Value {
    let revision = HELD
        .lock()
        .unwrap()
        .iter()
        .find(|(s, _)| s == session)
        .map(|(_, h)| h.revision)
        .unwrap_or(0);
    serde_json::json!({
        "session_id": session,
        // The stable id, read without a write: the caller persists it right
        // before the acquire is sent (`fleet_driver::acquiring_driver_id`).
        "driver_id": crate::screens::fleet_driver::driver_id(),
        "expected_revision": revision,
        "lease_seconds": 60,
    })
}

/// Who holds the active session, when it is another client.
pub fn held_by_other(store: &octoscode_store::Store) -> Option<String> {
    if let Ok(who) = std::env::var("OCTOSCODE_HELD_BY") {
        if !who.trim().is_empty() {
            return Some(who);
        }
    }
    let active = store.active_session()?;
    HELD.lock()
        .unwrap()
        .iter()
        .find(|(s, _)| *s == active)
        .map(|(_, h)| h.label.clone())
        .map(|who| if crate::desk::active() && who.contains(':') { tr("another client").to_owned() } else { who })
}

/// Where each group's name was last drawn (window coordinates), by its index
/// in the projection: a Mac renames a workspace in place, its field laid over
/// the name (E7 6).
static GROUP_NAMES: std::sync::Mutex<Vec<(usize, Rect)>> = std::sync::Mutex::new(Vec::new());

fn note_group_name(group: usize, rect: Rect) {
    let mut names = GROUP_NAMES.lock().unwrap();
    match names.iter_mut().find(|(g, _)| *g == group) {
        Some(at) => at.1 = rect,
        None => names.push((group, rect)),
    }
}

fn group_name_rect(group: usize) -> Option<Rect> {
    GROUP_NAMES.lock().unwrap().iter().find(|(g, _)| *g == group).map(|(_, r)| *r)
}

/// Draw the sidebar tree's visible rows (the `thread_list` PortalList arm of
/// the shell's `draw_walk`). One template per row kind, every value from the
/// projection — nothing measured, nothing hardcoded.
pub fn draw_sidebar_list(cx: &mut Cx2d, list: &mut PortalList, store: &octoscode_store::Store, focus_row: Option<usize>) {
    use crate::screens::sidebar::{project, now_ms, split_chars, Row, RowDelete, Status};
    let proj = project(store, now_ms());
    list.set_item_range(cx, 0, proj.rows.len());
    while let Some(id) = list.next_visible_item(cx) {
        let Some(row) = proj.rows.get(id) else { continue };
        match row {
            Row::Group { group, label, count, expanded, menu_open } => {
                let item = list.item(cx, id, id!(SbGroupTpl));
                item.label(cx, ids!(sb_g_label)).set_text(cx, label);
                item.widget(cx, ids!(sb_g_open)).set_visible(cx, *expanded);
                item.widget(cx, ids!(sb_g_closed)).set_visible(cx, !*expanded);
                // Board 4: a collapsed group shows its session count.
                item.widget(cx, ids!(sb_g_count)).set_visible(cx, !*expanded && *count > 0);
                item.label(cx, ids!(sb_g_count_label)).set_text(cx, &count.to_string());
                item.widget(cx, ids!(sb_g_more_on)).set_visible(cx, *menu_open);
                item.draw_all_unscoped(cx);
                if crate::desk::active() {
                    note_group_name(*group, item.widget(cx, ids!(sb_g_label)).area().rect(cx));
                }
            }
            Row::Session { title, time, status, selected, matched, aside, delete, renaming, .. } => {
                let item = list.item(cx, id, id!(SbRowTpl));
                // #18 — the delete ×, or the confirmation in place of the row.
                // A rename puts its field in place of both.
                {
                    let asking = matches!(delete, RowDelete::Confirming | RowDelete::Deleting) && !*renaming;
                    let plain = !asking && !*renaming;
                    item.widget(cx, ids!(sb_r_body)).set_visible(cx, plain);
                    item.widget(cx, ids!(sb_r_ctx)).set_visible(cx, plain);
                    item.widget(cx, ids!(sb_r_open)).set_visible(cx, plain);
                    // A Mac's source list draws no × on its rows: the row's
                    // context menu holds Delete.
                    let cross = *delete == RowDelete::Offered && !crate::desk::active();
                    item.widget(cx, ids!(sb_r_del)).set_visible(cx, plain && cross);
                    item.widget(cx, ids!(sb_r_del_room)).set_visible(cx, cross);
                    item.widget(cx, ids!(sb_r_ask)).set_visible(cx, asking);
                    item.widget(cx, ids!(sb_r_rename)).set_visible(cx, *renaming);
                    if *renaming {
                        // The field follows the rename's own text (a row
                        // redrawn into another item keeps what was typed).
                        let typed = crate::screens::sidebar::chat_title();
                        let field = item.text_input(cx, ids!(sb_r_rename_input));
                        if field.text() != typed {
                            field.set_text(cx, &typed);
                        }
                    }
                    if asking {
                        let busy = *delete == RowDelete::Deleting;
                        item.label(cx, ids!(sb_r_ask_title)).set_text(cx, title);
                        item.widget(cx, ids!(sb_r_ask_q)).set_visible(cx, !busy);
                        item.widget(cx, ids!(sb_r_ask_no_box)).set_visible(cx, !busy);
                        item.widget(cx, ids!(sb_r_ask_yes_box)).set_visible(cx, !busy);
                        item.widget(cx, ids!(sb_r_ask_busy)).set_visible(cx, busy);
                        // A24: a list row is drawn from data (the static pass skips lists).
                        item.label(cx, ids!(sb_r_ask_q)).set_text(cx, tr("Delete?"));
                        item.label(cx, ids!(sb_r_ask_no_label)).set_text(cx, tr("Cancel"));
                        item.label(cx, ids!(sb_r_ask_yes_label)).set_text(cx, tr("Delete"));
                        item.label(cx, ids!(sb_r_ask_busy)).set_text(cx, tr("Deleting…"));
                    }
                }
                // A29 — the aside marker (`screens::sidebar` sets it only on
                // a Session that is not on screen).
                {
                    use octoscode_store::domains::btw::Mark;
                    item.widget(cx, ids!(sb_r_aside)).set_visible(cx, aside.is_some());
                    item.widget(cx, ids!(sb_r_aside_run)).set_visible(cx, *aside == Some(Mark::Answering));
                    item.widget(cx, ids!(sb_r_aside_fail)).set_visible(cx, *aside == Some(Mark::Failed));
                    item.label(cx, ids!(sb_r_aside_label)).set_text(cx, crate::screens::btw::MARK_LABEL);
                }
                item.widget(cx, ids!(sb_r_sel)).set_visible(cx, *selected && !crate::desk::fleet_is_selected());
                item.widget(cx, ids!(sb_r_focus)).set_visible(cx, focus_row == Some(id));
                for (wid, st) in [
                    (live_id!(sb_st_run), Status::Running),
                    (live_id!(sb_st_wait), Status::Waiting),
                    (live_id!(sb_st_done), Status::Done),
                    (live_id!(sb_st_fail), Status::Failed),
                ] {
                    item.widget(cx, &[wid]).set_visible(cx, *status == st);
                }
                // The board's hollow circle marks an idle row only in the
                // flat (All) list, where the statuses are the point of the
                // view; the grouped tree keeps idle rows clean (web: idle
                // shows no dot, ProductSidebar.tsx:1227).
                let flat = crate::screens::sidebar::mode() == crate::screens::sidebar::Mode::Flat;
                item.widget(cx, ids!(sb_st_idle))
                    .set_visible(cx, *status == Status::Idle && flat);
                match matched {
                    Some(m) => {
                        let (pre, hit, post) = split_chars(title, *m);
                        item.label(cx, ids!(sb_r_pre)).set_text(cx, &pre);
                        item.label(cx, ids!(sb_r_hit)).set_text(cx, &hit);
                        item.label(cx, ids!(sb_r_post)).set_text(cx, &post);
                        item.widget(cx, ids!(sb_r_hl)).set_visible(cx, true);
                        item.widget(cx, ids!(sb_r_title)).set_visible(cx, false);
                    }
                    None => {
                        item.label(cx, ids!(sb_r_title)).set_text(cx, title);
                        item.widget(cx, ids!(sb_r_hl)).set_visible(cx, false);
                        item.widget(cx, ids!(sb_r_title)).set_visible(cx, true);
                    }
                }
                item.label(cx, ids!(sb_r_time)).set_text(cx, time);
                item.draw_all_unscoped(cx);
                // A rename just started: the field takes the keys, its text
                // selected (typing replaces the title). A row redrawn into
                // another item hands them to that item's field.
                if *renaming {
                    let started = crate::screens::sidebar::take_focus_chat_title();
                    if started || crate::screens::sidebar::chat_title_item() != Some(id) {
                        crate::screens::sidebar::set_chat_title_item(id);
                        item.widget(cx, ids!(sb_r_rename_input)).set_key_focus(cx);
                    }
                    if started {
                        if let Some(mut f) = item.text_input(cx, ids!(sb_r_rename_input)).borrow_mut() {
                            f.select_all(cx);
                        };
                    }
                }
            }
            Row::Note(text) => {
                let item = list.item(cx, id, id!(SbNoteTpl));
                item.label(cx, ids!(sb_n_text)).set_text(cx, text);
                item.draw_all_unscoped(cx);
            }
            Row::ClearSearch => {
                let item = list.item(cx, id, id!(SbClearTpl));
                // A24: a list row is drawn from data (the static pass skips lists).
                item.label(cx, ids!(sb_c_text)).set_text(cx, &crate::desk::title(tr("Clear search")));
                item.draw_all_unscoped(cx);
            }
            Row::Divider => {
                let item = list.item(cx, id, id!(SbDividerTpl));
                item.draw_all_unscoped(cx);
            }
        }
    }
}

/// What a click in the sidebar tree means (the host performs it through the
/// one-owner tables).
#[derive(Debug, Clone, PartialEq)]
pub enum TreeClick {
    /// `(action id, index)` for `perform_action`.
    Action(&'static str, usize),
    /// The "⋯" of group `index`, with the button's rect (the menu anchors to it).
    Menu(usize, Rect),
    /// A right-click (or a long press) on the chat at store `index`, at
    /// the press (window coordinates).
    ChatMenu(usize, (f64, f64)),
}

/// Route the tree's row clicks: group header -> `workspace.toggle`, "⋯" ->
/// `workspace.menu`, session row -> `session.open` with its STORE index (its
/// × / confirmation -> `session.delete[.cancel|.confirm]`), "Clear search" ->
/// `search.clear`.
pub fn sidebar_list_clicks(cx: &mut Cx, list: &PortalListRef, store: &octoscode_store::Store, actions: &Actions) -> Vec<TreeClick> {
    use crate::screens::sidebar::{project, now_ms, Row};
    let mut out = Vec::new();
    let items = list.items_with_actions(actions);
    if items.is_empty() {
        return out;
    }
    let proj = project(store, now_ms());
    for (item_id, item) in items {
        let Some(row) = proj.rows.get(item_id) else { continue };
        match row {
            Row::Group { group, .. } => {
                let more = item.button(cx, ids!(sb_g_more));
                if more.clicked(actions) {
                    if crate::desk::active() {
                        more.reset_hover(cx);
                    }
                    let rect = item.widget(cx, ids!(sb_g_more)).area().rect(cx);
                    out.push(TreeClick::Menu(*group, rect));
                } else if item.button(cx, ids!(sb_g_hit)).clicked(actions) {
                    out.push(TreeClick::Action("workspace.toggle", *group));
                }
            }
            Row::Session { store_index, renaming, .. } => {
                // The rename field is read by `rename_field_intent`.
                if *renaming {
                    continue;
                }
                // The context menu by touch: a long press (a right-click is
                // `secondary_press`'s).
                if let Some(at) = row_menu_press(&item.view(cx, ids!(sb_r_ctx)), actions) {
                    out.push(TreeClick::ChatMenu(*store_index, at));
                    continue;
                }
                // #18 — the × and the confirmation sit above the open hit.
                if item.button(cx, ids!(sb_r_del_hit)).clicked(actions) {
                    out.push(TreeClick::Action("session.delete", *store_index));
                } else if item.button(cx, ids!(sb_r_ask_no)).clicked(actions) {
                    out.push(TreeClick::Action("session.delete.cancel", *store_index));
                } else if item.button(cx, ids!(sb_r_ask_yes)).clicked(actions) {
                    out.push(TreeClick::Action("session.delete.confirm", *store_index));
                } else if item.button(cx, ids!(sb_r_open)).clicked(actions) {
                    out.push(TreeClick::Action("session.open", *store_index));
                }
            }
            Row::ClearSearch => {
                if item.button(cx, ids!(sb_c_hit)).clicked(actions) {
                    out.push(TreeClick::Action("search.clear", 0));
                }
            }
            Row::Note(_) | Row::Divider => {}
        }
    }
    out
}

/// The chat rename field in its row: its live text is mirrored into the
/// sidebar state (a row redrawn into another item keeps it); Return saves;
/// Escape or the field losing the keys (a click elsewhere) keeps the title.
///
/// Only the item holding the keys counts: a field the row left (redrawn
/// into another item) losing them is the hand-over, not a cancel.
fn rename_field_intent(cx: &mut Cx, list: &PortalListRef, actions: &Actions) -> Option<Intent> {
    use crate::screens::sidebar;
    let at = sidebar::chat_title_item()?;
    let (_, item) = list.items_with_actions(actions).into_iter().find(|(i, _)| *i == at)?;
    let field = item.text_input(cx, ids!(sb_r_rename_input));
    if let Some(t) = field.changed(actions) {
        sidebar::set_chat_title(&t);
    }
    if let Some((t, _)) = field.returned(actions) {
        return Some(Intent::RenameChat(t));
    }
    if field.escaped(actions) || field.key_focus_lost(actions) {
        return Some(Intent::Action("session.rename.cancel", 0));
    }
    None
}

/// What a right-click (or a long press) does while a menu is open: on a
/// chat row outside the menu it opens that row's menu there, anywhere else
/// outside the menu it closes it, on the menu itself nothing. `row` is a
/// chat row's press, `elsewhere` the menu layer's (window coordinates).
fn open_menu_press(menu: Rect, row: Option<(usize, (f64, f64))>, elsewhere: Option<(f64, f64)>) -> Option<Intent> {
    let outside = |at: (f64, f64)| !menu.contains(dvec2(at.0, at.1));
    match row {
        Some((i, at)) if outside(at) => Some(Intent::ChatMenu(i, at)),
        _ => elsewhere.filter(|at| outside(*at)).map(|_| Intent::CloseMenu),
    }
}

/// Where a chat row's context menu was asked for by touch: a long press
/// (touch has no right button). A right-click is read from the press itself
/// ([`secondary_press`]): OctoSense's makepad makes a view's press the
/// primary button's, so no view reports a right-click there.
fn row_menu_press(ctx: &ViewRef, actions: &Actions) -> Option<(f64, f64)> {
    actions.filter_widget_actions_cast::<ViewAction>(ctx.widget_uid()).find_map(|a| match a {
        ViewAction::FingerLongPress(e) => Some((e.abs.x, e.abs.y)),
        _ => None,
    })
}

/// A right-click at `at` (window coordinates), read from the press itself:
/// OctoSense's makepad makes a view's press the primary button's (a right
/// click isn't a click), so the rows' `sb_r_ctx` and the menu layer's
/// `sb_menu_ctx` never report one there. The outcome is a long press's: on
/// a chat row it opens that row's menu; with a menu open, a press outside
/// it opens the menu of the row under it or closes it. Nothing during a
/// workspace rename, nor while Settings shows.
pub fn secondary_press(cx: &mut Cx, view: &View, store: &octoscode_store::Store, settings_open: bool, at: (f64, f64)) -> Option<Intent> {
    use crate::screens::sidebar;
    let sb = sidebar::snapshot();
    if settings_open || sb.renaming.is_some() {
        return None;
    }
    let list = view.portal_list(cx, ids!(thread_list));
    let first = list.first_id();
    let drawn: Vec<(usize, Rect)> = (first..=first + list.visible_items())
        .filter_map(|id| list.get_item(id).map(|(_, item)| (id, item.area().rect(cx))))
        .collect();
    let rows = sidebar::project(store, sidebar::now_ms()).rows;
    let row = chat_row_under(&rows, &drawn, at).map(|i| (i, at));
    let chat_menu = sidebar::chat_menu(store);
    let sort_open = sidebar::sort_menu_open();
    if sb.menu_for.is_some() || chat_menu.is_some() || sort_open {
        let shown = if chat_menu.is_some() {
            ids!(sb_chat_menu)
        } else if sort_open {
            ids!(sb_sort_menu)
        } else {
            ids!(sb_menu)
        };
        let menu = view.widget(cx, shown).area().rect(cx);
        return open_menu_press(menu, row, Some(at));
    }
    row.map(|(i, at)| Intent::ChatMenu(i, at))
}

/// The chat row a right-click at `at` lands on, as its store index: `drawn`
/// holds each drawn list item's id and rect. Only a chat row has a menu, and
/// not while its title is a field.
fn chat_row_under(rows: &[crate::screens::sidebar::Row], drawn: &[(usize, Rect)], at: (f64, f64)) -> Option<usize> {
    use crate::screens::sidebar::Row;
    drawn.iter().find_map(|(id, rect)| match rows.get(*id) {
        Some(Row::Session { store_index, renaming: false, .. }) if rect.contains(dvec2(at.0, at.1)) => Some(*store_index),
        _ => None,
    })
}

/// The board-2 capture fixture (`OCTOSCODE_BOARD2_SEED`, the
/// `OCTOSCODE_SYNTHETIC_LIVE` precedent: a deterministic store, no transport):
/// workspaces "octos" / "octoscode-app", the five threads with the board's
/// relative times, one session per status, `server/shutdown` advertised, the
/// v4-flash model and Thinking: On. Written through the SAME store setters the
/// live client folds into, so every row is drawn by the production projection.
/// `empty` makes the active session a fresh, empty chat (board 10).
pub fn seed_board2(store: &octoscode_store::Store, variant: &str) {
    use octoscode_store::domains::approval::PendingQuestion;
    use octoscode_store::domains::profile::ProfileLlmModel;
    use octoscode_store::timeline::EntryKind;
    use octoscode_store::Session;
    let now = crate::screens::sidebar::now_ms();
    let at = |min: u64| Some(crate::screens::sidebar::rfc3339_from_ms(now - min * 60_000));
    let row = |id: &str, title: &str, min: u64, running: bool| Session {
        id: id.into(),
        title: Some(title.into()),
        message_count: 2,
        updated_at: at(min),
        last_prompt: None,
        active_turn: running,
    };
    let mut sessions = vec![
        row("b2:s1", "Fix steer queue drop on reconnect", 2, true),
        row("b2:s2", "Add session fork", 60, false),
        row("b2:s3", "Review PR #2566", 26 * 60, false),
        row("b2:s4", "Bump octos-core to a6ea8505", 120, false),
        row("b2:s5", "Why is hydrate slow?", 27 * 60, false),
    ];
    if variant == "empty" {
        sessions.insert(0, Session {
            id: "b2:new".into(),
            title: None,
            message_count: 0,
            updated_at: at(0),
            last_prompt: None,
            active_turn: false,
        });
    }
    // A deterministic fixture: no remembered workspaces from this machine.
    crate::screens::recents::set_store(std::sync::Arc::new(crate::screens::recents::MemoryStore::new()));
    store.set_connection("Live".into(), true);
    store.set_sessions(sessions);
    for id in ["b2:s1", "b2:s2", "b2:s3", "b2:new"] {
        store.domains.session.set_workspace_root(id, "/home/user/src/octos");
    }
    for id in ["b2:s4", "b2:s5"] {
        store.domains.session.set_workspace_root(id, "/home/user/src/octoscode-app");
    }
    // Waiting: an outstanding question; Done / Failed: settled turns.
    store.domains.approval.set_question(PendingQuestion {
        question_id: "b2:q".into(),
        session_id: "b2:s2".into(),
        turn_id: "b2:t2".into(),
        title: "Which branch?".into(),
        body: String::new(),
        questions: serde_json::Value::Null,
        ..Default::default()
    });
    let tl = &store.domains.session.timeline;
    tl.append("b2:s3", Some("b2:t3".into()), EntryKind::ASSISTANT_TEXT, "Reviewed.".into());
    store.domains.turn.set_terminal("b2:t3", "completed");
    tl.append("b2:s4", Some("b2:t4".into()), EntryKind::ASSISTANT_TEXT, "Build failed.".into());
    store.domains.turn.set_terminal("b2:t4", "errored");
    let active = if variant == "empty" { "b2:new" } else { "b2:s1" };
    store.set_active(Some(active.into()));
    if variant != "empty" {
        tl.upsert_user_message(
            "b2:s1",
            "b2:t1",
            "Fix the steer queue so queued steers survive a reconnect",
            serde_json::json!({}),
        );
        tl.append(
            "b2:s1",
            Some("b2:t1".into()),
            EntryKind::ASSISTANT_TEXT,
            "I found the root cause in steer/queue.py.".into(),
        );
    }
    store
        .domains
        .config
        .set_supported_methods(vec!["server/shutdown".to_owned(), "session/list".to_owned()]);
    store.domains.profile.set_llm_models(vec![ProfileLlmModel {
        model: "deepseek-v4-flash".into(),
        provider: "deepseek".into(),
        title: "v4-flash".into(),
        family: None,
        route: None,
        selected: true,
        available: true,
    }]);
    store.domains.session.set_show_reasoning(active, true);
    store.domains.session.set_thinking_effort(active, "medium");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A13 (judge: the defaults strip wrapped to 3 lines at 360 px) — on a
    /// phone the line ends at a whole segment with "· …" inside the label's
    /// 256 px; a line that fits stays whole.
    #[test]
    fn the_defaults_line_is_cut_at_a_whole_segment() {
        use crate::screens::board3::ui::{text_w, Face};
        let line = "New chat defaults · Ask for approval · Workspace write · deepseek-v4-flash · Thinking: On";
        let phone = fit_segments(line, 360.0 - 104.0);
        assert!(phone.ends_with(" · …") && line.starts_with(phone.trim_end_matches(" · …")), "{phone}");
        assert!(phone.starts_with("New chat defaults · Ask for approval"), "{phone}");
        assert!(text_w(&phone, 13.0, Face::Regular) <= 256.0, "{phone}");
        assert_eq!(fit_segments(line, 900.0), line, "a line that fits stays whole");
        assert_eq!(fit_segments("New chat defaults", 10.0), "New chat defaults", "the first segment stays");
    }

    #[test]
    fn the_header_actions_never_cover_the_tabs_or_the_title() {
        // PR #1's resizable sidebar narrows a desktop pane: judged at 469 px
        // (the sidebar at its 520 bound) "Copy as Markdown" covered
        // "Trajectory" and the session title was gone; at 569 px the title had
        // 37 px (tools/walk/sidebar_resize_walk.py).
        // 420 px: the narrowest pane the sidebar's bound leaves.
        for pane in [420.0, 469.0, 520.0, 569.0, 640.0, 709.0, 900.0, 1200.0] {
            for copy in [Some(("Copy as Markdown", false)), Some(("Copied", true)), None] {
                let (reserve, labelled) = header_actions_fit(pane, false, copy, true);
                let title = pane - 12.0 - header_tabs_w(!labelled) - reserve;
                // A copy result's word shows for 1.5 s beside the icon: the
                // title gives way meanwhile, never the tabs.
                let need = if copy.is_some_and(|(_, busy)| busy) { 60.0 } else { 120.0 };
                assert!(
                    title >= need,
                    "a {pane} px pane leaves the title {title} px (reserve {reserve}, labelled {labelled}, copy {copy:?})"
                );
            }
        }
        // A wide pane keeps every label; the phone stays icon-only.
        assert!(header_actions_fit(1200.0, false, Some(("Copy as Markdown", false)), true).1);
        assert_eq!(header_actions_fit(360.0, true, None, true), (104.0, false));
    }

    /// A25 — GeneralSettingsContent.tsx:213-247 on board 2's toggle.
    #[test]
    fn the_notifications_row_shows_toggle_pending_unavailable_and_alert_states() {
        use crate::attention::AttentionSettings as S;
        let base = S { enabled: false, pending: false, available: true, message: "m".into(), error: false };
        assert_eq!(notify_row(&base), NotifyRow { toggle: Some(false), state: "", message: "m".into(), alert: false });
        assert_eq!(notify_row(&S { enabled: true, ..base.clone() }).toggle, Some(true), "aria-pressed");
        let pending = notify_row(&S { pending: true, ..base.clone() });
        assert_eq!((pending.toggle, pending.state), (None, "Enabling…"), "no toggle to press while asking");
        let unavailable = notify_row(&S { available: false, ..base.clone() });
        assert_eq!((unavailable.toggle, unavailable.state), (None, "Unavailable"), "the web's disabled button");
        let error = notify_row(&S { error: true, ..base.clone() });
        assert_eq!((error.toggle, error.alert), (Some(false), true), "an error is an alert, the toggle stays");
    }

    #[test]
    fn every_section_round_trips_its_id() {
        for s in Section::ALL {
            assert_eq!(Section::from_id(s.id()), Some(s));
        }
        assert_eq!(Section::from_id("nope"), None);
    }

    #[test]
    fn the_chrome_icons_resolve_to_files() {
        // Every icon the DSL names must exist in BOTH inks (a missing svg
        // draws 0x0 silently).
        let src = include_str!("chrome.rs");
        let mut names: Vec<&str> = src
            .split("crate::chrome::icon(\"")
            .skip(1)
            .filter_map(|s| s.split('"').next())
            .collect();
        names.sort();
        names.dedup();
        assert!(names.len() >= 15, "scanner found too few icons: {names:?}");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/icons");
        for n in names {
            for suffix in ["", "-dark"] {
                let f = dir.join(format!("oc_{n}{suffix}.svg"));
                assert!(f.is_file(), "missing icon {}", f.display());
            }
        }
    }

    /// A right-click while a menu is open: another chat row's menu opens at
    /// the press, anywhere else outside the menu closes it, and the menu
    /// itself (a row drawn under it included) ignores it.
    #[test]
    fn a_right_click_outside_the_open_menu_moves_or_closes_it() {
        let menu = Rect { pos: dvec2(140.0, 320.0), size: dvec2(168.0, 76.0) };
        let on_menu = (200.0, 350.0);
        assert_eq!(open_menu_press(menu, Some((2, (120.0, 360.0))), Some((120.0, 360.0))), Some(Intent::ChatMenu(2, (120.0, 360.0))));
        assert_eq!(open_menu_press(menu, None, Some((700.0, 400.0))), Some(Intent::CloseMenu));
        assert_eq!(open_menu_press(menu, Some((1, on_menu)), Some(on_menu)), None);
        assert_eq!(open_menu_press(menu, None, Some(on_menu)), None);
        assert_eq!(open_menu_press(menu, None, None), None);
    }

    /// A right-click is read from the press itself: it lands on the chat
    /// row under it, never on a workspace header, a row being renamed or
    /// the space beside the rows.
    #[test]
    fn a_right_click_finds_the_chat_row_under_it() {
        use crate::screens::sidebar::{Row, RowDelete, Status};
        let chat = |store_index, renaming| Row::Session {
            store_index,
            title: "Search drops the last character".into(),
            time: "6:18 PM".into(),
            status: Status::Idle,
            selected: false,
            matched: None,
            aside: None,
            delete: RowDelete::None,
            renaming,
        };
        let rows = vec![
            Row::Group { group: 0, label: "lumen".into(), count: 2, expanded: true, menu_open: false },
            chat(4, false),
            chat(7, true),
        ];
        let row = |y: f64| Rect { pos: dvec2(60.0, y), size: dvec2(204.0, 28.0) };
        let drawn = [(0, row(200.0)), (1, row(228.0)), (2, row(256.0))];
        assert_eq!(chat_row_under(&rows, &drawn, (90.0, 240.0)), Some(4), "a chat row");
        assert_eq!(chat_row_under(&rows, &drawn, (90.0, 210.0)), None, "a workspace header has no chat menu");
        assert_eq!(chat_row_under(&rows, &drawn, (90.0, 270.0)), None, "nor has a row being renamed");
        assert_eq!(chat_row_under(&rows, &drawn, (300.0, 240.0)), None, "beside the rows");
        assert_eq!(chat_row_under(&rows, &[], (90.0, 240.0)), None, "no row drawn");
    }
}
