//! The Crow settings window: language, look, animation, defaults for new
//! folders and an about page. Changes apply live, like in the folder popover.

use crate::app::App;
use crate::edit::Edit;
use crate::ffi::*;
use crate::i18n::{self, tr};
use crate::popup::*;
use crate::preview;
use crate::settings::PRESETS;
use crate::uikit::*;
use crate::util::*;
use alloc::string::String;
use alloc::vec::Vec;

const BACKGROUNDS: [u32; 8] = [
    0xFF1D1E23, 0xFF131417, 0xFF26282F, 0xFF1A2130, 0xFF261E2B, 0xFF1C2822, 0xFF2A2420, 0xFF000000,
];

/// Draws the whole window. Returns true when the user asked to close it.
pub fn build(app: &mut App, st: &mut PrefsState, ui: &mut Ui, m: f32, pw: f32, ph: f32, scroll: &mut f32, content_h: &mut f32) -> bool {
    let sc = ui.sc;
    let bar = PREFS_BAR * sc;
    let side = PREFS_SIDE * sc;

    // title bar
    let mut close = false;
    if let Some(cv) = ui.cv.as_deref_mut() {
        let gs = (22.0 * sc) as i32;
        let px = crate::art::logo(gs);
        cv.blit(&px, gs, gs, m + 18.0 * sc, m + (bar - gs as f32) / 2.0, gs as f32, gs as f32, 256);
        cv.rrect(m, m + bar - 1.0 * sc, pw, 1.0 * sc, 0.0, ui.th.border, ui.th.border, 255, 1.0);
        cv.rrect(m + side, m + bar, 1.0 * sc, ph - bar, 0.0, ui.th.border, ui.th.border, 255, 1.0);
    }
    let tc = ui.th.text;
    ui.text_mid(tr("prefs.title"), m + 50.0 * sc, m, bar, 14.0, FW_SEMIBOLD, tc, false);
    let cs = 32.0 * sc;
    if ui.icon_button(9900, Ic::Close, m + pw - cs - 10.0 * sc, m + (bar - cs) / 2.0, cs) {
        close = true;
    }

    // sidebar
    let pages: [(Ic, &str); 5] = [
        (Ic::Gear, tr("prefs.general")),
        (Ic::Palette, tr("prefs.appearance")),
        (Ic::Clock, tr("prefs.animation")),
        (Ic::Plus, tr("prefs.new_folders")),
        (Ic::Info, tr("prefs.about")),
    ];
    ui.x = m + 10.0 * sc;
    ui.w = side - 20.0 * sc;
    ui.y = m + bar + 10.0 * sc;
    for (k, (ic, label)) in pages.iter().enumerate() {
        if ui.nav(9800 + k as u32, *ic, label, st.page == k) && st.page != k {
            st.page = k;
            st.picker = None;
            st.focus = 0;
            st.lang.set_open(false);
            // every page opens from its top
            *scroll = 0.0;
        }
    }

    // content, scrolling under the title bar
    let top = m + bar;
    let bottom = m + ph - 8.0 * sc;
    ui.view = (top, bottom);
    // An open dropdown covers what's under it, and a click elsewhere only closes it.
    let langs = if st.page == 0 { languages() } else { Vec::new() };
    if st.lang.open {
        st.focus = 3;
        let (mx, my) = (ui.inp.mx, ui.inp.my);
        if ui.inp.pressed && !st.lang.contains(mx, my) && !st.lang.on_trigger(mx, my) {
            st.lang.set_open(false);
            st.focus = 0;
            ui.block = [-1e9, -1e9, 1e9, 1e9];
        } else {
            ui.block = st.lang.panel;
        }
    }
    if let Some(cv) = ui.cv.as_deref_mut() {
        cv.set_clip((m + side + 1.0) as i32, top as i32, (m + pw) as i32, bottom as i32);
    }
    ui.x = m + side + 24.0 * sc;
    ui.w = pw - side - 48.0 * sc;
    ui.y = top + 18.0 * sc - *scroll;
    let start = ui.y;
    let title = pages[st.page].1;
    let (x, y) = (ui.x, ui.y);
    ui.text(title, x, y, 19.0, FW_SEMIBOLD, tc, false);
    ui.y += 30.0 * sc;
    match st.page {
        0 => general(app, st, ui, &langs),
        1 => appearance(app, st, ui),
        2 => animation(app, ui),
        3 => defaults(app, st, ui),
        _ => about(app, ui),
    }
    if ui.released_id != 0 || ui.inp.released {
        app.save();
    }
    ui.block = [0.0; 4];
    if st.page == 0 {
        lang_list(app, st, ui, &langs);
    }
    // room below the last option, so nothing sits on the bottom edge
    *content_h = ui.y - start + 36.0 * sc;
    *scroll = scroll.min((*content_h - (bottom - top)).max(0.0));
    draw_scrollbar(ui, *content_h, *scroll, top, bottom, m + pw - 7.0 * sc);
    if let Some(cv) = ui.cv.as_deref_mut() {
        cv.reset_clip();
    }
    close
}

/// "Same as Windows" and then every language, as (code, name).
fn languages() -> Vec<(String, String)> {
    let mut v = alloc::vec![(String::from("auto"), String::from(tr("prefs.language_auto")))];
    v.extend(i18n::available());
    v
}

fn current_language(app: &App, langs: &[(String, String)]) -> usize {
    let cur = &app.g.language;
    langs.iter().position(|l| l.0.eq_ignore_ascii_case(cur)).unwrap_or(0)
}

fn general(app: &mut App, st: &mut PrefsState, ui: &mut Ui, langs: &[(String, String)]) {
    let d = crate::config::Global::default();
    let sel = current_language(app, langs);
    if ui.section_reset(tr("prefs.language"), sel != 0) {
        st.lang.set_open(false);
        app.set_language("auto");
    }
    let full = ui.w;
    ui.w = full.min(ui.s(340.0));
    ui.tip_rect(ui.x, ui.y, ui.w, ui.s(34.0), tr("tip.language"));
    if ui.select_box(1200, &langs[sel].1, &mut st.lang) {
        let open = !st.lang.open;
        st.lang.set_open(open);
        st.focus = if open { 3 } else { 0 };
        if open {
            // start with the current language in view
            st.lang.scroll = (sel as f32 - 2.0).max(0.0) * ui.s(32.0);
        }
    }
    ui.w = full;

    ui.section(tr("prefs.system"));
    let mut auto_start = app.g.autostart;
    let y0 = ui.y;
    ui.reset_on = auto_start != d.autostart;
    if ui.toggle(1300, tr("prefs.startup"), &mut auto_start) {
        app.g.autostart = auto_start;
        crate::store::set_autostart(auto_start);
    }
    ui.tip_since(y0, tr("tip.startup"));
    if ui.reset() {
        app.g.autostart = d.autostart;
        crate::store::set_autostart(d.autostart);
    }
    let mut dm = app.g.desktop_menu;
    let y0 = ui.y;
    ui.reset_on = dm != d.desktop_menu;
    if ui.toggle(1310, tr("prefs.desktop_menu"), &mut dm) {
        app.g.desktop_menu = dm;
        crate::store::set_desktop_menu(dm);
    }
    ui.tip_since(y0, tr("tip.desktop_menu"));
    if ui.reset() {
        app.g.desktop_menu = d.desktop_menu;
        crate::store::set_desktop_menu(d.desktop_menu);
    }
    // updates come through the installer, so a portable copy doesn't offer it
    if crate::update::is_installed() {
        let mut cu = crate::update::enabled();
        let y0 = ui.y;
        ui.reset_on = !cu;
        if ui.toggle(1315, tr("prefs.check_updates"), &mut cu) {
            crate::update::set_enabled(cu);
        }
        ui.tip_since(y0, tr("tip.check_updates"));
        if ui.reset() {
            crate::update::set_enabled(true);
        }
    }
    let mut blur = app.g.blur;
    let y0 = ui.y;
    ui.reset_on = blur != d.blur;
    if ui.toggle(1330, tr("prefs.blur"), &mut blur) {
        app.g.blur = blur;
        app.render_all();
    }
    ui.tip_since(y0, tr("tip.blur"));
    if ui.reset() {
        app.g.blur = d.blur;
        app.render_all();
    }

    if ui.section_reset(tr("prefs.search_title"), app.g.hotkey != d.hotkey) {
        app.g.hotkey = d.hotkey;
        app.hotkey_ok = app.set_hotkey();
    }
    let mut hk = app.g.hotkey as usize;
    let y0 = ui.y;
    if ui.segmented(1340, &[tr("prefs.off"), "Ctrl + Alt + Space", "Ctrl + Shift + Space"], &mut hk) {
        app.g.hotkey = hk as u8;
        app.hotkey_ok = app.set_hotkey();
    }
    ui.tip_since(y0, tr("prefs.search_help"));
    if !app.hotkey_ok && app.g.hotkey != 0 {
        let dc = ui.th.danger;
        ui.paragraph(tr("prefs.hotkey_taken"), 12.5, dc);
    }

    ui.section(tr("prefs.backup"));
    let half = (ui.w - ui.s(8.0)) / 2.0;
    let x0 = ui.x;
    ui.tip_rect(x0, ui.y, half, ui.s(34.0), tr("tip.backup_save"));
    ui.tip_rect(x0 + half + ui.s(8.0), ui.y, half, ui.s(34.0), tr("tip.backup_load"));
    let save = ui.button(1350, tr("prefs.backup_save"), Some(Ic::Out), 0, x0, half);
    let load = ui.button(1360, tr("prefs.backup_load"), Some(Ic::Refresh), 0, x0 + half + ui.s(8.0), half);
    ui.y += ui.s(34.0);
    if save || load {
        // the file dialog opens once this window is done drawing
        unsafe { PostMessageW(app.msg, crate::app::WM_CROW_BACKUP, if save { 1 } else { 2 }, 0) };
    }
}

/// The open language list, drawn over the page.
fn lang_list(app: &mut App, st: &mut PrefsState, ui: &mut Ui, langs: &[(String, String)]) {
    let sel = current_language(app, langs);
    let items: Vec<(&str, &str)> = langs.iter().map(|l| (l.1.as_str(), l.0.as_str())).collect();
    let font = ui.fonts.get(ui.face, (13.0 * ui.sc) as i32, FW_NORMAL);
    if let Some(k) = ui.dropdown(1210, &mut st.lang, &items, sel, font, tr("prefs.search"), tr("prefs.no_match")) {
        st.lang.set_open(false);
        st.focus = 0;
        if k != sel {
            app.set_language(&langs[k].0);
        }
    }
}

fn picker(app: &mut App, st: &mut PrefsState, ui: &mut Ui, which: Pick, current: u32) {
    let Some((p, mut h, mut s, mut v)) = st.picker else { return };
    if p != which {
        return;
    }
    if ui.hsv_picker(1450, &mut h, &mut s, &mut v) {
        st.picker = Some((p, h, s, v));
        let c = hsv(h, s, v);
        if st.focus != 2 {
            st.hex = Edit::new(&to_w(&hex(c)), 7, false);
        }
        apply(app, which, c);
    }
    let font = ui.fonts.get(ui.face, (13.0 * ui.sc) as i32, FW_NORMAL);
    if st.focus != 2 && st.hex.text.is_empty() {
        st.hex = Edit::new(&to_w(&hex(current)), 7, false);
    }
    if ui.field(1460, &mut st.hex, st.focus == 2, font) {
        st.focus = 2;
    }
}

fn toggle_picker(st: &mut PrefsState, which: Pick, current: u32) {
    if matches!(st.picker, Some((p, ..)) if p == which) {
        st.picker = None;
    } else {
        let (h, s, v) = to_hsv(current);
        st.picker = Some((which, h, s, v));
        st.hex = Edit::new(&to_w(&hex(current)), 7, false);
    }
    st.focus = 0;
}

fn apply(app: &mut App, which: Pick, c: u32) {
    match which {
        Pick::Background => {
            app.g.bg = (app.g.bg & 0xFF00_0000) | (c & 0x00FF_FFFF);
            app.render_all();
        }
        Pick::DefaultColor => app.g.def_color = c | 0xFF00_0000,
        _ => {}
    }
}

/// The hex field of the color picker was edited.
pub fn hex_changed(app: &mut App) {
    let Some(Popup { kind: Kind::Prefs(st), .. }) = app.prefs.as_deref_mut() else { return };
    let text = from_w(&st.hex.text);
    let Some((which, ..)) = st.picker else { return };
    if text.len() == 7 {
        if let Some(c) = crate::svg::parse_color(text.as_bytes()) {
            let (h, s, v) = to_hsv(c);
            st.picker = Some((which, h, s, v));
            apply(app, which, c);
        }
    }
}

fn appearance(app: &mut App, st: &mut PrefsState, ui: &mut Ui) {
    let d = crate::config::Global::default();
    if ui.section_reset(tr("prefs.background"), app.g.bg & 0x00FF_FFFF != d.bg & 0x00FF_FFFF) {
        st.picker = None;
        apply(app, Pick::Background, d.bg);
    }
    let bg = app.g.bg;
    let y0 = ui.y;
    let picked = ui.swatches(1400, &BACKGROUNDS, bg, true);
    // the picture shows the color under the pointer
    let hi = ui.hot_item;
    let over = if hi >= 0 && (hi as usize) < BACKGROUNDS.len() { (preview::BG, BACKGROUNDS[hi as usize] as i64) } else { (preview::NONE, 0) };
    ui.tip_since_over(y0, tr("tip.background"), preview::CARD, over);
    if let Some(c) = picked {
        if c == 0 {
            toggle_picker(st, Pick::Background, bg | 0xFF00_0000);
        } else {
            st.picker = None;
            apply(app, Pick::Background, c);
        }
    }
    picker(app, st, ui, Pick::Background, bg | 0xFF00_0000);
    let op = round((app.g.bg >> 24) as f32 * 100.0 / 255.0);
    let y0 = ui.y;
    ui.reset_on = app.g.bg >> 24 != d.bg >> 24;
    if let Some(v) = ui.slider(1500, tr("prefs.opacity"), op, 40.0, 100.0, 1.0, "%") {
        let a = (v * 255.0 / 100.0 + 0.5) as u32;
        app.g.bg = (app.g.bg & 0x00FF_FFFF) | (a.min(255) << 24);
        app.render_all();
    }
    ui.tip_since_pic(y0, tr("tip.opacity"), crate::preview::CARD);
    if ui.reset() {
        app.g.bg = (app.g.bg & 0x00FF_FFFF) | (d.bg & 0xFF00_0000);
        app.render_all();
    }
    let y0 = ui.y;
    ui.reset_on = app.g.radius != d.radius;
    if let Some(v) = ui.slider(1510, tr("prefs.radius"), app.g.radius as f32, 0.0, 28.0, 1.0, " px") {
        app.g.radius = v as i32;
        app.render_all();
    }
    ui.tip_since_pic(y0, tr("tip.radius"), crate::preview::CARD);
    if ui.reset() {
        app.g.radius = d.radius;
        app.render_all();
    }

    if ui.section_reset(tr("pop.header"), app.g.header != d.header) {
        app.g.header = d.header;
        app.render_all();
    }
    let mut hs = app.g.header as usize;
    let y0 = ui.y;
    if ui.segmented(1520, &[tr("pop.header_tint"), tr("pop.header_band"), tr("pop.header_line"), tr("pop.header_none")], &mut hs) {
        app.g.header = hs as u8;
        app.render_all();
    }
    let hi = ui.hot_item;
    let over = if hi >= 0 { (preview::HEADER, hi as i64) } else { (preview::HEADER, app.g.header as i64) };
    ui.tip_since_over(y0, tr("tip.header_all"), preview::CARD, over);
    let y0 = ui.y;
    ui.reset_on = app.g.header_strength != d.header_strength;
    if let Some(v) = ui.slider(1530, tr("prefs.header_strength"), app.g.header_strength as f32, 0.0, 100.0, 1.0, "%") {
        app.g.header_strength = v as i32;
        app.render_all();
    }
    ui.tip_since_pic(y0, tr("tip.header_strength"), crate::preview::CARD);
    if ui.reset() {
        app.g.header_strength = d.header_strength;
        app.render_all();
    }

    ui.section(tr("pop.size"));
    let shown = match st.preview {
        Some((1540, v)) => v,
        _ => app.g.font_size as f32,
    };
    let y0 = ui.y;
    ui.reset_on = app.g.font_size != d.font_size;
    if let Some(v) = ui.slider(1540, tr("prefs.text_size"), shown, 9.0, 16.0, 1.0, " px") {
        st.preview = Some((1540, v));
    }
    // while dragging, the picture follows the value that is applied on release
    let fv = match st.preview {
        Some((1540, v)) => v,
        _ => app.g.font_size as f32,
    };
    ui.tip_since_over(y0, tr("tip.text_size"), preview::CARD, (preview::FONT, fv as i64));
    if ui.reset() {
        st.preview = None;
        app.g.font_size = d.font_size;
        app.g.title_size = d.title_size;
        app.relayout_all();
    }
    let shown_icon = match st.preview {
        Some((1550, v)) => v,
        _ => app.g.icon_size as f32,
    };
    let y0 = ui.y;
    ui.reset_on = app.g.icon_size != d.icon_size;
    if let Some(v) = ui.slider(1550, tr("pop.shortcut_icons"), shown_icon, 28.0, 96.0, 2.0, " px") {
        st.preview = Some((1550, v));
    }
    let iv = match st.preview {
        Some((1550, v)) => v,
        _ => app.g.icon_size as f32,
    };
    ui.tip_since_over(y0, tr("tip.icon_size"), preview::CARD, (preview::ICON, iv as i64));
    if ui.reset() {
        st.preview = None;
        app.g.icon_size = d.icon_size;
        app.relayout_all();
    }
    if ui.released_id == 1540 || ui.released_id == 1550 {
        if let Some((id, v)) = st.preview.take() {
            if id == 1540 {
                app.g.font_size = v as i32;
                app.g.title_size = v as i32 + 1;
            } else {
                app.g.icon_size = v as i32;
            }
            app.relayout_all();
        }
    }
    let mut sh = app.g.shadow;
    let y0 = ui.y;
    ui.reset_on = sh != d.shadow;
    if ui.toggle(1560, tr("prefs.shadow"), &mut sh) {
        app.g.shadow = sh;
        app.render_all();
    }
    ui.tip_since_pic(y0, tr("tip.shadow"), crate::preview::CARD);
    if ui.reset() {
        app.g.shadow = d.shadow;
        app.render_all();
    }
}

fn animation(app: &mut App, ui: &mut Ui) {
    let d = crate::config::Global::default();
    let y0 = ui.y;
    ui.reset_on = app.g.anim_ms != d.anim_ms;
    if let Some(v) = ui.slider(1600, tr("prefs.duration"), app.g.anim_ms as f32, 80.0, 500.0, 10.0, " ms") {
        app.g.anim_ms = v as u32;
    }
    ui.tip_since(y0, tr("tip.duration"));
    if ui.reset() {
        app.g.anim_ms = d.anim_ms;
    }
    let y0 = ui.y;
    ui.reset_on = app.g.hover_delay != d.hover_delay;
    if let Some(v) = ui.slider(1610, tr("prefs.open_after"), app.g.hover_delay as f32, 0.0, 600.0, 10.0, " ms") {
        app.g.hover_delay = v as u32;
    }
    ui.tip_since(y0, tr("tip.open_after"));
    if ui.reset() {
        app.g.hover_delay = d.hover_delay;
    }
    let y0 = ui.y;
    ui.reset_on = app.g.close_delay != d.close_delay;
    if let Some(v) = ui.slider(1620, tr("prefs.close_after"), app.g.close_delay as f32, 0.0, 1200.0, 20.0, " ms") {
        app.g.close_delay = v as u32;
    }
    ui.tip_since(y0, tr("tip.close_after"));
    if ui.reset() {
        app.g.close_delay = d.close_delay;
    }
}

fn defaults(app: &mut App, st: &mut PrefsState, ui: &mut Ui) {
    let d = crate::config::Global::default();
    if ui.section_reset(tr("prefs.default_color"), app.g.def_color != d.def_color) {
        app.g.def_color = d.def_color;
        st.picker = None;
    }
    let mut auto = app.g.def_color == 0;
    let y0 = ui.y;
    if ui.toggle(1700, tr("prefs.color_auto"), &mut auto) {
        app.g.def_color = if auto { 0 } else { PRESETS[0] };
        st.picker = None;
    }
    ui.tip_since(y0, tr("tip.color_auto"));
    if !auto {
        let c = app.g.def_color;
        let y0 = ui.y;
        let picked = ui.swatches(1710, &PRESETS, c, true);
        ui.tip_since(y0, tr("tip.def_color"));
        if let Some(n) = picked {
            if n == 0 {
                toggle_picker(st, Pick::DefaultColor, c);
            } else {
                st.picker = None;
                app.g.def_color = n;
            }
        }
        picker(app, st, ui, Pick::DefaultColor, c);
    }
    ui.section(tr("pop.size"));
    let y0 = ui.y;
    ui.reset_on = app.g.def_size != d.def_size;
    if let Some(v) = ui.slider(1720, tr("prefs.default_folder_icon"), app.g.def_size as f32, 40.0, 128.0, 4.0, " px") {
        app.g.def_size = v as i32;
    }
    ui.tip_since(y0, tr("tip.def_icon"));
    if ui.reset() {
        app.g.def_size = d.def_size;
    }
    let y0 = ui.y;
    ui.reset_on = app.g.def_columns != d.def_columns;
    if let Some(v) = ui.slider(1730, tr("prefs.default_columns"), app.g.def_columns as f32, 1.0, 16.0, 1.0, "") {
        app.g.def_columns = v as i32;
    }
    ui.tip_since(y0, tr("tip.def_columns"));
    if ui.reset() {
        app.g.def_columns = d.def_columns;
    }
    let y0 = ui.y;
    let label = if app.g.def_autofit { tr("pop.rows_scroll") } else { tr("pop.rows_visible") };
    ui.reset_on = app.g.def_rows != d.def_rows;
    if let Some(v) = ui.slider(1740, label, app.g.def_rows as f32, 1.0, 12.0, 1.0, "") {
        app.g.def_rows = v as i32;
    }
    ui.tip_since(y0, tr("tip.def_rows"));
    if ui.reset() {
        app.g.def_rows = d.def_rows;
    }
    let mut af = app.g.def_autofit;
    let y0 = ui.y;
    ui.reset_on = af != d.def_autofit;
    if ui.toggle(1750, tr("pop.autofit"), &mut af) {
        app.g.def_autofit = af;
    }
    ui.tip_since(y0, tr("tip.def_autofit"));
    if ui.reset() {
        app.g.def_autofit = d.def_autofit;
    }
    ui.space(8.0);
    let y0 = ui.y;
    ui.reset_on = app.g.def_panel_rows != d.def_panel_rows;
    if let Some(v) = ui.slider(1760, tr("prefs.default_panel_rows"), app.g.def_panel_rows as f32, 1.0, 12.0, 1.0, "") {
        app.g.def_panel_rows = v as i32;
    }
    ui.tip_since(y0, tr("tip.def_panel_rows"));
    if ui.reset() {
        app.g.def_panel_rows = d.def_panel_rows;
    }

    ui.section(tr("pop.behavior"));
    let mut lab = app.g.def_label;
    let y0 = ui.y;
    ui.reset_on = lab != d.def_label;
    if ui.toggle(1770, tr("pop.show_label"), &mut lab) {
        app.g.def_label = lab;
    }
    ui.tip_since(y0, tr("tip.def_label"));
    if ui.reset() {
        app.g.def_label = d.def_label;
    }
    let mut lock = app.g.def_locked;
    let y0 = ui.y;
    ui.reset_on = lock != d.def_locked;
    if ui.toggle(1780, tr("pop.lock"), &mut lock) {
        app.g.def_locked = lock;
    }
    ui.tip_since(y0, tr("tip.def_lock"));
    if ui.reset() {
        app.g.def_locked = d.def_locked;
    }
}

fn about(app: &mut App, ui: &mut Ui) {
    let sc = ui.sc;
    if let Some(cv) = ui.cv.as_deref_mut() {
        let gs = (64.0 * sc) as i32;
        let px = crate::art::logo(gs);
        cv.blit(&px, gs, gs, ui.x, ui.y, gs as f32, gs as f32, 256);
    }
    let (x, y) = (ui.x + 80.0 * sc, ui.y + 8.0 * sc);
    let (tc, mc) = (ui.th.text, ui.th.muted);
    ui.text("Crow DO", x, y, 22.0, FW_SEMIBOLD, tc, false);
    let mut v = String::from(tr("prefs.version"));
    v.push(' ');
    v.push_str(env!("CROW_VERSION"));
    ui.text(&v, x, y + 32.0 * sc, 13.0, FW_NORMAL, mc, false);
    let by = tr("prefs.created_by").replace("{}", env!("CARGO_PKG_AUTHORS"));
    ui.text(&by, x, y + 52.0 * sc, 13.0, FW_NORMAL, mc, false);
    ui.y += 92.0 * sc;
    ui.paragraph(tr("prefs.translate"), 13.0, mc);
    ui.space(6.0);
    let half = (ui.w - ui.s(8.0)) / 2.0;
    let x0 = ui.x;
    let x1 = x0 + half + ui.s(8.0);
    let bh = ui.s(34.0);
    ui.tip_rect(x0, ui.y, half, bh, tr("tip.project_page"));
    ui.tip_rect(x1, ui.y, half, bh, tr("tip.edit_ini"));
    let site = ui.button(1890, tr("prefs.project_page"), Some(Ic::GitHub), 0, x0, half);
    let ini = ui.button(1900, tr("prefs.edit_ini"), Some(Ic::File), 0, x1, half);
    ui.y += ui.s(42.0);
    use crate::update::{CHECKING, FAILED, FOUND, LATEST};
    let checking = app.update_state == CHECKING;
    ui.tip_rect(x0, ui.y, half, bh, tr("tip.check_now"));
    ui.tip_rect(x1, ui.y, half, bh, tr("tip.quit"));
    let check = ui.button(1920, tr(if checking { "prefs.checking" } else { "prefs.check_now" }), Some(Ic::Refresh), 0, x0, half);
    let quit = ui.button(1910, tr("prefs.quit"), Some(Ic::Power), 2, x1, half);
    ui.y += ui.s(34.0);
    let status = match app.update_state {
        LATEST => Some("prefs.up_to_date"),
        FAILED => Some("prefs.check_failed"),
        FOUND => Some("prefs.update_found"),
        _ => None,
    };
    if let Some(k) = status {
        ui.space(8.0);
        ui.paragraph(tr(k), 13.0, mc);
    }
    if check && !checking {
        // Updates come through the installer. A copy that isn't the installed
        // one opens the releases page instead.
        if crate::update::is_installed() && crate::update::check_now() {
            app.update_state = CHECKING;
        } else {
            let url = wz(&to_w(&crate::update::releases_page()));
            unsafe { ShellExecuteW(0, core::ptr::null(), url.as_ptr(), core::ptr::null(), core::ptr::null(), SW_SHOWNORMAL) };
        }
    }
    if site {
        let url = wz(&to_w(env!("CARGO_PKG_REPOSITORY")));
        unsafe { ShellExecuteW(0, core::ptr::null(), url.as_ptr(), core::ptr::null(), core::ptr::null(), SW_SHOWNORMAL) };
    }
    if ini {
        app.open_ini();
    }
    if quit {
        unsafe { PostQuitMessage(0) };
    }
}
