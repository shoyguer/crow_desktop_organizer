//! Actions on one or more shortcuts of a folder. Each one that moves or
//! removes files keeps what's needed to undo it.

use crate::app::App;
use crate::store;
use crate::undo::{say, say_n, to_trash, Back, Step, Undo};
use crate::util::*;
use alloc::vec::Vec;

impl App {
    /// What an action on shortcut `j` applies to: the whole selection when `j` is part of it.
    pub fn targets(&self, i: usize, j: usize) -> Vec<usize> {
        let f = &self.wins[i];
        if f.is_sel(j) { f.selected() } else { alloc::vec![j] }
    }

    pub fn open_items(&mut self, i: usize, js: &[usize]) {
        for &j in js {
            if j < self.wins[i].items.len() {
                store::launch(&self.wins[i].item_path(j));
            }
        }
        self.wins[i].clear_sel();
        self.collapse(i);
        self.render(i);
    }

    /// Takes shortcuts out of folder `i` with `go`, which returns where each one ended up.
    fn take_out(&mut self, i: usize, js: &[usize], go: &mut dyn FnMut(&[u16]) -> Option<WString>) -> Vec<Step> {
        let id = self.wins[i].cfg.id;
        let mut steps = Vec::new();
        let mut js: Vec<usize> = js.iter().copied().filter(|&j| j < self.wins[i].items.len()).collect();
        js.sort_unstable();
        for &j in &js {
            let name = self.wins[i].items[j].clone();
            if let Some(now) = go(&self.wins[i].item_path(j)) {
                steps.push(Step { now, back: Back::Folder(id, j), name });
            }
        }
        let f = &mut self.wins[i];
        f.items.retain(|n| !steps.iter().any(|s| weq_ic(&s.name, n)));
        f.sel.clear();
        f.sync_order();
        f.invalidate_content();
        self.relayout(i);
        steps
    }

    /// Deletes shortcuts. They can be brought back with undo, and later end up in the Recycle Bin.
    pub fn delete_items(&mut self, i: usize, js: &[usize]) {
        let steps = self.take_out(i, js, &mut |p| to_trash(p));
        let n = steps.len();
        self.save();
        self.remember(Undo { steps, folder: None }, say_n("toast.deleted_one", "toast.deleted_many", n));
    }

    /// Puts shortcuts back on the desktop.
    pub fn export_items(&mut self, i: usize, js: &[usize]) {
        let steps = self.take_out(i, js, &mut |p| store::export_to_desktop(p));
        for s in &steps {
            self.desk_known_add(&s.now);
        }
        let n = steps.len();
        self.save();
        self.remember(Undo { steps, folder: None }, say_n("toast.desktop_one", "toast.desktop_many", n));
    }

    /// Moves shortcuts from folder `i` into folder `k`, at position `at` or at the end.
    pub fn move_items(&mut self, i: usize, js: &[usize], k: usize, at: Option<usize>) {
        let dir = self.wins[k].dir.clone();
        let steps = self.take_out(i, js, &mut |p| store::move_to(p, &dir, file_name(p)));
        let f = &mut self.wins[k];
        let mut at = at.unwrap_or(f.items.len()).min(f.items.len());
        for s in &steps {
            f.items.insert(at, file_name(&s.now).to_vec());
            at += 1;
        }
        f.sync_order();
        f.invalidate_content();
        f.place(&self.g);
        self.render(k);
        self.save();
        let name = self.wins[k].cfg.name.clone();
        let text = say(if steps.len() == 1 { "toast.moved_one" } else { "toast.moved_many" }, &name);
        self.remember(Undo { steps, folder: None }, text);
    }

    /// Moves shortcuts to a new position in their own folder, keeping their order.
    pub fn reorder_items(&mut self, i: usize, js: &[usize], at: usize) {
        let f = &mut self.wins[i];
        let mut js: Vec<usize> = js.iter().copied().filter(|&j| j < f.items.len()).collect();
        js.sort_unstable();
        let before = js.iter().filter(|&&j| j < at).count();
        let moving: Vec<WString> = js.iter().map(|&j| f.items[j].clone()).collect();
        for &j in js.iter().rev() {
            f.items.remove(j);
        }
        let mut at = (at - before).min(f.items.len());
        for n in moving {
            f.items.insert(at, n);
            at += 1;
        }
        f.sync_order();
        f.invalidate_content();
    }

    /// Deletes a folder or panel and puts its shortcuts back on the desktop.
    pub fn delete_folder(&mut self, i: usize) {
        self.close_popup(false);
        let cfg = self.wins[i].cfg.clone();
        let all: Vec<usize> = (0..self.wins[i].items.len()).collect();
        let steps = self.take_out(i, &all, &mut |p| store::export_to_desktop(p));
        for s in &steps {
            self.desk_known_add(&s.now);
        }
        if !self.wins[i].items.is_empty() {
            // Some file couldn't be moved, maybe because it's open. Keep the
            // folder with what's left instead of losing it.
            self.wins[i].rescan();
            self.refresh(i);
            self.save();
            let n = steps.len();
            self.remember(Undo { steps, folder: None }, say_n("toast.desktop_one", "toast.desktop_many", n));
            return;
        }
        let dir = self.wins[i].dir.clone();
        self.remove_folder(i);
        unsafe {
            crate::ffi::DeleteFileW(wz(&store::IconCache::path(&dir)).as_ptr());
            crate::ffi::RemoveDirectoryW(wz(&dir).as_ptr());
        }
        self.save();
        let text = say("toast.folder_deleted", &cfg.name);
        self.remember(Undo { steps, folder: Some(cfg) }, text);
    }
}

// ---------------------------------------------------------------- keyboard
impl App {
    /// Keys pressed while a folder has the keyboard.
    pub fn folder_key(&mut self, i: usize, vk: usize) {
        use crate::ffi::*;
        let ctrl = unsafe { GetKeyState(VK_CONTROL) } < 0;
        let shift = unsafe { GetKeyState(VK_SHIFT) } < 0;
        if !self.wins[i].expanded() || self.wins[i].rolled() {
            return;
        }
        let l = self.wins[i].layout(&self.g);
        let n = self.wins[i].shown() as i32;
        match vk {
            VK_ESCAPE => {
                let f = &mut self.wins[i];
                if f.filtering() {
                    f.filter.clear();
                    f.refilter();
                    self.relayout(i);
                } else if !f.clear_sel() {
                    self.collapse(i);
                }
            }
            VK_RETURN => {
                let t = self.wins[i].selected();
                if !t.is_empty() {
                    self.open_items(i, &t);
                }
                return;
            }
            VK_DELETE => {
                let t = self.wins[i].selected();
                if !t.is_empty() {
                    self.delete_items(i, &t);
                }
                return;
            }
            VK_F2 => {
                let t = self.wins[i].selected();
                if t.len() == 1 {
                    self.start_edit(i, crate::folder::EditTarget::Item(t[0]), None);
                }
                return;
            }
            0x41 if ctrl => self.wins[i].select_all(),
            0x5A if ctrl => {
                self.undo_last();
                return;
            }
            VK_BACK => {
                let f = &mut self.wins[i];
                if f.filter.pop().is_some() {
                    self.filtered(i);
                }
                return;
            }
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR | VK_NEXT => {
                if n == 0 {
                    return;
                }
                let f = &mut self.wins[i];
                let cur = if f.cursor_i >= 0 { f.slot_of(f.cursor_i as usize).map_or(-1, |s| s as i32) } else { -1 };
                let page = l.cols * l.rows_vis;
                let to = if cur < 0 {
                    0
                } else {
                    match vk {
                        VK_LEFT => cur - 1,
                        VK_RIGHT => cur + 1,
                        VK_UP => cur - l.cols,
                        VK_DOWN => cur + l.cols,
                        VK_HOME => 0,
                        VK_END => n - 1,
                        VK_PRIOR => cur - page,
                        _ => cur + page,
                    }
                };
                let j = f.at_slot(to.clamp(0, n - 1) as usize);
                if shift {
                    f.select_range(j);
                } else {
                    f.select_only(j);
                }
                f.reveal(&self.g, j);
            }
            _ => return,
        }
        self.render(i);
    }

    /// Typing in a folder filters its shortcuts by name.
    pub fn folder_char(&mut self, i: usize, c: u16) {
        // Ctrl alone is a shortcut, but Ctrl with Alt is AltGr typing a character
        let ctrl = unsafe { crate::ffi::GetKeyState(crate::ffi::VK_CONTROL) < 0 && crate::ffi::GetKeyState(0x12) >= 0 };
        let f = &mut self.wins[i];
        if c < 0x20 || c == 0x7F || ctrl || !f.expanded() || f.rolled() || f.filter.len() >= 40 {
            return;
        }
        f.filter.push(c);
        self.filtered(i);
    }

    /// The filter changed: the first match gets selected, so Enter opens it.
    fn filtered(&mut self, i: usize) {
        let f = &mut self.wins[i];
        f.refilter();
        f.scroll = 0.0;
        f.scroll_target = 0.0;
        f.sel.clear();
        if f.shown() > 0 {
            let j = f.at_slot(0);
            f.select_only(j);
        }
        self.relayout(i);
    }
}
