//! Contents of the settings popover. Every change shows up on the folder
//! right away. Sizes that need icons to be redrawn apply when the slider is
//! released, so dragging stays smooth.

use crate::app::App;
use crate::config::Mode;
use crate::edit::Edit;
use crate::ffi::*;
use crate::popup::*;
use crate::preview;
use crate::uikit::*;
use crate::util::*;
use crate::i18n::tr;

pub const PRESETS: [u32; 10] = [
    0xFFF5B841, 0xFF3D8BFD, 0xFF34C759, 0xFFFF453A, 0xFF8E6CFF,
    0xFFFF6FAE, 0xFFFF9F0A, 0xFF32C8E8, 0xFF5B6270, 0xFFE3E8F0,
];
const TINTS: [u32; 8] = [
    0xFFFFFFFF, 0xFF1E1F24, 0xFFF5B841, 0xFF3D8BFD, 0xFF34C759, 0xFFFF6FAE, 0xFF8E6CFF, 0xFF32C8E8,
];

pub fn build(app: &mut App, st: &mut SettingsState, ui: &mut Ui) {
    let Some(i) = app.by_id(st.folder) else { return };
    folder_tab(app, i, st, ui);
    // everything that is not about this folder lives in the settings window
    ui.space(10.0);
    let (x, w) = (ui.x, ui.w);
    let y0 = ui.y;
    let all = ui.button(800, tr("pop.all_settings"), Some(Ic::Palette), 0, x, w);
    ui.tip_rect(x, y0, w, ui.s(34.0), tr("tip.all_settings"));
    if all {
        // This popover is busy drawing, so open the window right after it.
        unsafe { PostMessageW(app.msg, crate::app::WM_CROW_PREFS, 0, 0) };
    }
    ui.y += ui.s(34.0);
}

fn picker(app: &mut App, i: usize, st: &mut SettingsState, ui: &mut Ui, which: Pick, current: u32) {
    let Some((p, mut h, mut s, mut v)) = st.picker else { return };
    if p != which {
        return;
    }
    let changed = ui.hsv_picker(250, &mut h, &mut s, &mut v);
    st.picker = Some((p, h, s, v));
    let c = hsv(h, s, v);
    if changed {
        if st.focus != 2 {
            st.hex = Edit::new(&to_w(&hex(c)), 7, false);
        }
        // the SVG tint redraws icons, so it waits for the release
        if which != Pick::Tint {
            app.apply_pick(i, which, c);
        }
    }
    if which == Pick::Tint && (ui.released_id == 250 || ui.released_id == 251) {
        app.apply_pick(i, which, c);
    }
    let font = ui.fonts.get(ui.face, (13.0 * ui.sc) as i32, FW_NORMAL);
    if st.focus != 2 && st.hex.text.is_empty() {
        st.hex = Edit::new(&to_w(&hex(current)), 7, false);
    }
    if ui.field(260, &mut st.hex, st.focus == 2, font) {
        st.focus = 2;
    }
}

fn toggle_picker(st: &mut SettingsState, which: Pick, current: u32) {
    if matches!(st.picker, Some((p, ..)) if p == which) {
        st.picker = None;
    } else {
        let (h, s, v) = to_hsv(current);
        st.picker = Some((which, h, s, v));
        st.hex = Edit::new(&to_w(&hex(current)), 7, false);
    }
    st.focus = 0;
}

fn folder_tab(app: &mut App, i: usize, st: &mut SettingsState, ui: &mut Ui) {
    let font = ui.fonts.get(ui.face, (13.0 * ui.sc) as i32, FW_NORMAL);
    let title = if app.wins[i].cfg.mode == Mode::Panel { tr("pop.this_panel") } else { tr("pop.this_folder") };
    let (tx, ty) = (ui.x, ui.y + ui.s(6.0));
    let tc = ui.th.text;
    ui.text(title, tx, ty, 15.0, FW_SEMIBOLD, tc, false);
    ui.y += ui.s(22.0);
    ui.section(tr("pop.name"));
    let y0 = ui.y;
    if ui.field(100, &mut st.name, st.focus == 1, font) {
        st.focus = 1;
    }
    ui.tip_since(y0, tr("tip.name"));

    ui.section(tr("pop.type"));
    let mut mode = (app.wins[i].cfg.mode == Mode::Panel) as usize;
    let y0 = ui.y;
    if ui.segmented(110, &[tr("pop.type_folder"), tr("pop.type_panel")], &mut mode) {
        app.set_mode(i, mode == 1);
    }
    ui.tip_since(y0, tr("tip.type"));

    let color = app.wins[i].cfg.color;
    let def_color = app.default_color(app.wins[i].cfg.id);
    if ui.section_reset(tr("pop.color"), color & 0x00FF_FFFF != def_color & 0x00FF_FFFF) {
        st.picker = None;
        app.apply_pick(i, Pick::Folder, def_color);
    }
    let y0 = ui.y;
    let picked = ui.swatches(200, &PRESETS, color, true);
    let hi = ui.hot_item;
    let over = if hi >= 0 && (hi as usize) < PRESETS.len() { (preview::COLOR, PRESETS[hi as usize] as i64) } else { (preview::NONE, 0) };
    ui.tip_since_over(y0, tr("tip.color"), preview::CARD, over);
    if let Some(c) = picked {
        if c == 0 {
            toggle_picker(st, Pick::Folder, color);
        } else {
            st.picker = None;
            app.apply_pick(i, Pick::Folder, c);
        }
    }
    picker(app, i, st, ui, Pick::Folder, color);

    ui.section(tr("pop.icon"));
    let has_icon = !app.wins[i].cfg.icon.is_empty();
    let half = (ui.w - ui.s(8.0)) / 2.0;
    let x0 = ui.x;
    let y0 = ui.y;
    ui.tip_rect(x0, y0, ui.w, ui.s(34.0), tr("tip.icon"));
    let def = ui.button(300, tr("pop.icon_default"), Some(Ic::Folder), if has_icon { 0 } else { 1 }, x0, half);
    let pick = ui.button(301, tr("pop.icon_choose"), Some(Ic::Image), 0, x0 + half + ui.s(8.0), half);
    ui.y += ui.s(34.0 + 10.0);
    if def && has_icon {
        app.wins[i].cfg.icon.clear();
        app.refresh(i);
    }
    if pick {
        app.pick_folder_icon(i);
    }
    if ext_is(&to_w(&app.wins[i].cfg.icon), "svg") {
        let y0 = ui.y;
        let tint = app.wins[i].cfg.tint;
        if ui.label_reset(tr("pop.svg_color"), tint & 0x00FF_FFFF != 0x00FF_FFFF) {
            st.picker = None;
            app.apply_pick(i, Pick::Tint, 0xFFFFFFFF);
        }
        let picked = ui.swatches(320, &TINTS, tint, true);
        ui.tip_since(y0, tr("tip.svg_color"));
        if let Some(c) = picked {
            if c == 0 {
                toggle_picker(st, Pick::Tint, tint);
            } else {
                st.picker = None;
                app.apply_pick(i, Pick::Tint, c);
            }
        }
        picker(app, i, st, ui, Pick::Tint, tint);
    }

    if ui.section_reset(tr("pop.header"), app.wins[i].cfg.header.is_some()) {
        // back to the style every folder shares
        app.wins[i].cfg.header = None;
        app.render(i);
        app.save();
    }
    let mut hs = app.wins[i].cfg.header.unwrap_or(app.g.header) as usize;
    let y0 = ui.y;
    if ui.segmented(400, &[tr("pop.header_tint"), tr("pop.header_band"), tr("pop.header_line"), tr("pop.header_none")], &mut hs) {
        app.wins[i].cfg.header = Some(hs as u8);
        app.render(i);
        app.save();
    }
    let hi = ui.hot_item;
    let over = if hi >= 0 { (preview::HEADER, hi as i64) } else { (preview::NONE, 0) };
    ui.tip_since_over(y0, tr("tip.header"), preview::CARD, over);

    ui.section(tr("pop.size"));
    let hover = app.wins[i].cfg.mode == Mode::Hover;
    if hover {
        let y0 = ui.y;
        size_slider(app, i, st, ui, 500, tr("pop.folder_icon"), 40.0, 128.0, 4.0);
        ui.tip_since(y0, tr("tip.folder_icon"));
    }
    let y0 = ui.y;
    size_slider(app, i, st, ui, 510, tr("pop.shortcut_icons"), 28.0, 96.0, 2.0);
    let own = app.wins[i].cfg.icon_size;
    let iv = match st.preview {
        Some((510, v)) => v as i64,
        _ => (if own > 0 { own } else { app.g.icon_size }) as i64,
    };
    ui.tip_since_over(y0, tr("tip.shortcut_icons"), preview::CARD, (preview::ICON, iv));
    let cols = app.wins[i].cfg.columns as f32;
    let y0 = ui.y;
    ui.reset_on = app.wins[i].cfg.columns != app.g.def_columns;
    if let Some(v) = ui.slider(520, tr("pop.columns"), cols, 1.0, 16.0, 1.0, "") {
        app.wins[i].cfg.columns = v as i32;
        app.relayout(i);
    }
    ui.tip_since(y0, tr("tip.columns"));
    if ui.reset() {
        app.wins[i].cfg.columns = app.g.def_columns;
        app.relayout(i);
        app.save();
    }
    let rows = app.wins[i].cfg.rows as f32;
    let fit = hover && app.wins[i].cfg.autofit;
    let def_rows = if hover { app.g.def_rows } else { app.g.def_panel_rows };
    let y0 = ui.y;
    ui.reset_on = app.wins[i].cfg.rows != def_rows;
    if let Some(v) = ui.slider(530, if fit { tr("pop.rows_scroll") } else { tr("pop.rows_visible") }, rows, 1.0, 12.0, 1.0, "") {
        app.wins[i].cfg.rows = v as i32;
        app.relayout(i);
    }
    ui.tip_since(y0, tr("tip.rows"));
    if ui.reset() {
        app.wins[i].cfg.rows = def_rows;
        app.relayout(i);
        app.save();
    }
    // only folders can fit their shortcuts, a panel always keeps its size
    if hover {
        let mut af = app.wins[i].cfg.autofit;
        let y0 = ui.y;
        ui.reset_on = af != app.g.def_autofit;
        if ui.toggle(540, tr("pop.autofit"), &mut af) {
            app.wins[i].cfg.autofit = af;
            app.relayout(i);
            app.save();
        }
        ui.tip_since(y0, tr("tip.autofit"));
        if ui.reset() {
            app.wins[i].cfg.autofit = app.g.def_autofit;
            app.relayout(i);
            app.save();
        }
    }

    ui.section(tr("pop.behavior"));
    if hover {
        let mut lab = app.wins[i].cfg.label;
        let y0 = ui.y;
        ui.reset_on = lab != app.g.def_label;
        if ui.toggle(600, tr("pop.show_label"), &mut lab) {
            app.wins[i].cfg.label = lab;
            app.refresh(i);
            app.save();
        }
        ui.tip_since(y0, tr("tip.show_label"));
        if ui.reset() {
            app.wins[i].cfg.label = app.g.def_label;
            app.refresh(i);
            app.save();
        }
    }
    let mut locked = app.wins[i].cfg.locked;
    let y0 = ui.y;
    ui.reset_on = locked != app.g.def_locked;
    if ui.toggle(610, tr("pop.lock"), &mut locked) {
        app.wins[i].cfg.locked = locked;
        app.save();
    }
    ui.tip_since(y0, tr("tip.lock"));
    if ui.reset() {
        app.wins[i].cfg.locked = app.g.def_locked;
        app.save();
    }

    if ui.section_reset(tr("pop.auto_add"), !st.rules.text.is_empty()) {
        st.rules = Edit::new(&[], 200, false);
        st.focus = 0;
        app.wins[i].cfg.rules.clear();
        app.save();
    }
    let mc = ui.th.muted;
    let (fx, fy) = (ui.x, ui.y);
    if ui.field(620, &mut st.rules, st.focus == 3, font) {
        st.focus = 3;
    }
    ui.tip_since(fy, tr("pop.auto_help"));
    if st.rules.text.is_empty() && st.focus != 3 {
        ui.text_mid(tr("pop.auto_hint"), fx + ui.s(11.0), fy, ui.s(34.0), 13.0, FW_NORMAL, mc, false);
    }
    if !app.wins[i].cfg.rules.trim().is_empty() {
        let (x, w) = (ui.x, ui.w);
        ui.tip_rect(x, ui.y, w, ui.s(34.0), tr("tip.auto_now"));
        if ui.button(630, tr("pop.auto_now"), Some(Ic::Refresh), 0, x, w) {
            if app.sort_desktop(true) == 0 {
                app.toast(alloc::string::String::from(tr("toast.sorted_none")), false);
            }
        }
        ui.y += ui.s(42.0);
    }

    ui.space(12.0);
    // No confirmation needed, the shortcuts just go back to the desktop.
    let label = if app.wins[i].cfg.mode == Mode::Panel { tr("pop.delete_panel") } else { tr("pop.delete_folder") };
    let (x, w) = (ui.x, ui.w);
    ui.tip_rect(x, ui.y, w, ui.s(34.0), tr("tip.delete"));
    if ui.button(700, label, Some(Ic::Trash), 2, x, w) {
        app.delete_folder(i);
        return;
    }
    ui.y += ui.s(34.0);
}

/// Slider for sizes that need icons redrawn: shows the value live and applies
/// it when the mouse is released.
fn size_slider(app: &mut App, i: usize, st: &mut SettingsState, ui: &mut Ui, id: u32, label: &str, min: f32, max: f32, step: f32) {
    let f = &app.wins[i].cfg;
    let real = if id == 500 { f.size } else if f.icon_size > 0 { f.icon_size } else { app.g.icon_size } as f32;
    let shown = match st.preview {
        Some((pid, v)) if pid == id => v,
        _ => real,
    };
    // the folder icon starts at the size for new folders, shortcut icons follow the shared size
    ui.reset_on = if id == 500 { f.size != app.g.def_size } else { f.icon_size > 0 };
    if let Some(v) = ui.slider(id, label, shown, min, max, step, " px") {
        st.preview = Some((id, v));
    }
    if ui.reset() {
        if id == 500 {
            app.wins[i].cfg.size = app.g.def_size;
        } else {
            app.wins[i].cfg.icon_size = 0;
        }
        st.preview = None;
        app.refresh(i);
        app.save();
        return;
    }
    if ui.released_id == id {
        if let Some((pid, v)) = st.preview.take() {
            if pid == id {
                if id == 500 {
                    app.wins[i].cfg.size = v as i32;
                } else {
                    app.wins[i].cfg.icon_size = v as i32;
                }
                app.refresh(i);
                app.save();
            }
        }
    }
}
