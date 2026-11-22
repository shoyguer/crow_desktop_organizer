//! Search over every folder, opened with a global shortcut. Type part of a
//! name and press Enter, or click a result, to open it.

use crate::app::App;
use crate::edit::Edit;
use crate::ffi::*;
use crate::i18n::tr;
use crate::popup::{Kind, Popup, Slot};
use crate::store;
use crate::uikit::*;
use crate::util::*;
use alloc::string::String;
use alloc::vec::Vec;

/// Id of the global hotkey on the host window.
pub const HOTKEY_ID: i32 = 1;
/// Height of the search box area at the top (logical px).
pub const TOP: f32 = 60.0;
const ROW: f32 = 42.0;
const ROWS: usize = 8;

pub struct Entry {
    pub path: WString,
    pub label: String,
    pub folder: String,
    pub icon: Vec<u32>,
    pub isz: i32,
}

pub struct SearchState {
    pub query: Edit,
    pub all: Vec<Entry>,
    pub hits: Vec<usize>,
    /// Highlighted result, moved with the arrow keys.
    pub key: usize,
    /// The highlight just moved, so the list scrolls to show it.
    pub follow: bool,
    pub enter: bool,
    /// Window height that fits the results.
    pub want_h: i32,
}

impl SearchState {
    pub fn searched(&mut self) {
        self.key = 0;
        self.follow = true;
    }
}

impl App {
    /// Registers the search shortcut picked in the settings. Returns false when another app has it.
    pub fn set_hotkey(&mut self) -> bool {
        unsafe {
            UnregisterHotKey(self.msg, HOTKEY_ID);
            let mods = match self.g.hotkey {
                1 => MOD_CONTROL | MOD_ALT,
                2 => MOD_CONTROL | MOD_SHIFT,
                _ => return true,
            };
            RegisterHotKey(self.msg, HOTKEY_ID, mods | MOD_NOREPEAT, VK_SPACE as u32) != 0
        }
    }

    /// Opens the search, or closes it when it's already open.
    pub fn open_search(&mut self) {
        if matches!(self.popup.as_deref(), Some(Popup { kind: Kind::Search(_), closing: false, .. })) {
            self.close_popup(true);
            return;
        }
        self.close_popup(false);
        let p = self.make_search();
        self.open_slot(Slot::Pop, p);
    }

    /// The search window with every shortcut of every folder, ready to show.
    pub fn make_search(&mut self) -> alloc::boxed::Box<Popup> {
        let sc = unsafe { GetDpiForSystem() }.max(96) as f32 / 96.0;
        let isz = (24.0 * sc) as i32;
        let mut all = Vec::new();
        for k in 0..self.wins.len() {
            self.wins[k].prewarm(&self.g, &mut self.fonts);
            let f = &self.wins[k];
            for j in 0..f.items.len() {
                let icon = f.icon_copy(&self.g, j).map(|(px, s)| crate::gfx::fit_square(&px, s, s, isz)).unwrap_or_default();
                all.push(Entry {
                    path: f.item_path(j),
                    label: from_w(store::label(&f.dir, &f.items[j])),
                    folder: f.cfg.name.clone(),
                    icon,
                    isz,
                });
            }
        }
        let st = SearchState { query: Edit::new(&[], 60, false), all, hits: Vec::new(), key: 0, follow: false, enter: false, want_h: 0 };
        let mut p = Popup::new(Kind::Search(st), sc);
        let wa = crate::popup::work_area(crate::app::cursor());
        p.w = ((560.0 * sc) as i32).min(wa.right - wa.left - 40);
        p.h = ((TOP + ROW * ROWS as f32 + 10.0) * sc) as i32;
        p.x = wa.left + (wa.right - wa.left - p.w) / 2;
        p.y = wa.top + (wa.bottom - wa.top) / 5;
        p
    }
}

/// Draws the search. Returns true when it should close.
pub fn build(st: &mut SearchState, ui: &mut Ui, m: f32, pw: f32, ph: f32, scroll: &mut f32) -> bool {
    let sc = ui.sc;
    let q = from_w(&st.query.text);
    st.hits = (0..st.all.len()).filter(|&i| matches(&st.all[i].label, &q) || matches(&st.all[i].folder, &q)).collect();
    let n = st.hits.len();
    st.key = st.key.min(n.saturating_sub(1));
    let row = ROW * sc;
    st.want_h = ((TOP + 10.0) * sc + row * n.clamp(1, ROWS) as f32) as i32;

    // search box
    let font = ui.fonts.get(ui.face, (14.0 * sc) as i32, FW_NORMAL);
    ui.x = m + 12.0 * sc;
    ui.y = m + 12.0 * sc;
    ui.w = pw - 24.0 * sc;
    ui.field(1, &mut st.query, true, font);
    let mc = ui.th.muted;
    if st.query.text.is_empty() {
        ui.text_mid(tr("search.hint"), m + 25.0 * sc, m + 12.0 * sc, 34.0 * sc, 13.0, FW_NORMAL, mc, false);
    }
    let isz = 16.0 * sc;
    ui.icon(Ic::Search, m + pw - 12.0 * sc - isz - 11.0 * sc, m + 12.0 * sc + (34.0 * sc - isz) / 2.0, isz, mc);

    // results, scrolling under the box
    let top = m + TOP * sc;
    let bottom = m + ph - 6.0 * sc;
    let view = bottom - top;
    // keep the highlighted row in view after the keys move it
    let ky = st.key as f32 * row;
    if st.follow {
        st.follow = false;
        if ky < *scroll {
            *scroll = ky;
        } else if ky + row > *scroll + view {
            *scroll = ky + row - view;
        }
    }
    *scroll = clamp(*scroll, 0.0, (n as f32 * row - view).max(0.0));
    ui.view = (top, bottom);
    if let Some(cv) = ui.cv.as_deref_mut() {
        cv.set_clip(0, top as i32, cv.w, bottom as i32);
    }
    let mut pick = None;
    if st.enter {
        st.enter = false;
        if n > 0 {
            pick = Some(st.hits[st.key]);
        }
    }
    if n == 0 {
        ui.text_mid(tr("search.none"), m + 24.0 * sc, top, row, 13.0, FW_NORMAL, mc, false);
    }
    let (x, w) = (m + 6.0 * sc, pw - 12.0 * sc);
    for k in 0..n {
        let y = top + k as f32 * row - *scroll;
        if y + row < top || y > bottom {
            continue;
        }
        let e = &st.all[st.hits[k]];
        let id = 100 + st.hits[k] as u32;
        let (hot, clicked) = ui.interact(id, x, y, w, row);
        let ha = ui.anim.get(id, if hot || st.key == k { 1.0 } else { 0.0 });
        if ha > 0.0 {
            let c = ui.th.surface_hot;
            ui.fill(x, y + 1.0 * sc, w, row - 2.0 * sc, 8.0 * sc, c, ha);
        }
        if !e.icon.is_empty() {
            if let Some(cv) = ui.cv.as_deref_mut() {
                let s = e.isz as f32;
                cv.blit(&e.icon, e.isz, e.isz, round(x + 12.0 * sc), round(y + (row - s) / 2.0), s, s, 256);
            }
        }
        let tc = ui.th.text;
        ui.text_mid(&e.label, x + 48.0 * sc, y, row, 13.0, FW_NORMAL, tc, false);
        ui.text_mid(&e.folder, x + w - 14.0 * sc, y, row, 12.0, FW_NORMAL, mc, true);
        if hot {
            ui.cursor = IDC_HAND;
        }
        if clicked {
            pick = Some(st.hits[k]);
        }
    }
    if let Some(cv) = ui.cv.as_deref_mut() {
        cv.reset_clip();
    }
    crate::popup::draw_scrollbar(ui, n as f32 * row, *scroll, top, bottom, m + pw - 6.0 * sc);
    if let Some(k) = pick {
        store::launch(&st.all[k].path);
        return true;
    }
    false
}
