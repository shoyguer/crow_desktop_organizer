//! Undo for the last action that moved or removed shortcuts. A small notice
//! at the bottom of the screen offers it, and Ctrl+Z in a folder does the same.
//! Deleted shortcuts wait in a local trash until the undo is gone, and then
//! go to the Recycle Bin.

use crate::app::App;
use crate::config::Folder;
use crate::ffi::*;
use crate::popup::{Kind, Popup, Slot, ToastState};
use crate::store;
use crate::util::*;
use alloc::string::String;
use alloc::vec::Vec;

/// Where a file goes back to.
pub enum Back {
    /// A folder, at this position.
    Folder(u32, usize),
    /// A directory, like the desktop it came from.
    Dir(WString),
    /// A copy that only has to go away.
    Drop,
}

pub struct Step {
    /// Where the file is now.
    pub now: WString,
    pub back: Back,
    /// The name it had there.
    pub name: WString,
}

pub struct Undo {
    pub steps: Vec<Step>,
    /// A deleted folder to bring back first.
    pub folder: Option<Folder>,
}

/// %LOCALAPPDATA%\Crow DO\trash, where deleted shortcuts wait.
pub fn trash_dir() -> WString {
    let c = store::cache_dir();
    let d = wcat(&[parent_dir(&c), w!("\\trash")]);
    mkdir(&d);
    d
}

/// Moves a file into the trash and returns where it landed.
pub fn to_trash(path: &[u16]) -> Option<WString> {
    let dst = store::unique_path(&trash_dir(), file_name(path));
    unsafe { (MoveFileExW(wz(path).as_ptr(), wz(&dst).as_ptr(), MOVEFILE_COPY_ALLOWED) != 0).then_some(dst) }
}

/// Sends whatever is left in the trash to the Recycle Bin.
pub fn empty_trash() {
    let d = trash_dir();
    for f in list_files(&d) {
        store::recycle(&wcat(&[&d, w!("\\"), &f]));
    }
}

/// Text for a notice, with `{}` replaced.
pub fn say(key: &'static str, arg: &str) -> String {
    crate::i18n::tr(key).replace("{}", arg)
}

/// "Shortcut ..." for one, "{n} shortcuts ..." for more.
pub fn say_n(one: &'static str, many: &'static str, n: usize) -> String {
    let mut c = String::new();
    fmt_int(n as i64, &mut c);
    say(if n == 1 { one } else { many }, &c)
}

impl App {
    /// Keeps `u` as the thing to undo and shows a notice about it.
    pub fn remember(&mut self, u: Undo, text: String) {
        self.forget_undo();
        if !u.steps.is_empty() || u.folder.is_some() {
            self.undo = Some(u);
            self.toast(text, true);
        }
    }

    /// Drops the current undo. Its deleted shortcuts go to the Recycle Bin.
    pub fn forget_undo(&mut self) {
        let Some(u) = self.undo.take() else { return };
        let t = trash_dir();
        for s in &u.steps {
            if weq_ic(parent_dir(&s.now), &t) {
                store::recycle(&s.now);
            }
        }
    }

    /// Shows a notice at the bottom of the screen, with an Undo button when `undo` is set.
    pub fn toast(&mut self, text: String, undo: bool) {
        if let Some(p) = self.toast.take() {
            unsafe { DestroyWindow(p.hwnd) };
        }
        let sc = unsafe { GetDpiForSystem() }.max(96) as f32 / 96.0;
        let f = self.fonts.get(&self.g.font, (13.0 * sc) as i32, FW_NORMAL);
        let tw = crate::text::render(&to_w(&text), f, 2000, 1, false).w as f32;
        let mut p = Popup::new(Kind::Toast(ToastState { text, undo }), sc);
        p.w = (tw + if undo { 150.0 } else { 40.0 } * sc) as i32;
        p.h = (52.0 * sc) as i32;
        let wa = crate::popup::work_area(crate::app::cursor());
        p.x = wa.left + (wa.right - wa.left - p.w) / 2;
        p.y = wa.bottom - p.h - (28.0 * sc) as i32;
        self.show_toast(p);
    }

    /// Puts back what the last action moved or removed.
    pub fn undo_last(&mut self) {
        let Some(u) = self.undo.take() else { return };
        if let Some(p) = self.toast.as_mut() {
            p.closing = true;
            self.was_animating = false;
        }
        if let Some(cfg) = u.folder {
            if self.by_id(cfg.id).is_none() {
                let k = self.add_folder(cfg);
                // its shortcuts come back below, in their old order
                self.wins[k].items.clear();
            }
        }
        let mut touched: Vec<u32> = Vec::new();
        // positions were recorded smallest first, which is also the order that rebuilds them
        for st in u.steps.iter() {
            // take it out of the folder that has it now
            let from = parent_dir(&st.now);
            if let Some(k) = self.wins.iter().position(|w| weq_ic(&w.dir, from)) {
                let w = &mut self.wins[k];
                w.items.retain(|n| !weq_ic(n, file_name(&st.now)));
                touched.push(w.cfg.id);
            }
            let (dir, at) = match &st.back {
                Back::Folder(id, at) => match self.by_id(*id) {
                    Some(k) => (self.wins[k].dir.clone(), Some((k, *at))),
                    None => (store::desktop_dir(), None),
                },
                Back::Dir(d) => (d.clone(), None),
                Back::Drop => {
                    store::recycle(&st.now);
                    continue;
                }
            };
            let Some(dst) = store::move_to(&st.now, &dir, &st.name) else { continue };
            match at {
                Some((k, at)) => {
                    let w = &mut self.wins[k];
                    w.items.insert(at.min(w.items.len()), file_name(&dst).to_vec());
                    touched.push(w.cfg.id);
                }
                None => self.desk_known_add(&dst),
            }
        }
        for id in touched {
            if let Some(k) = self.by_id(id) {
                let w = &mut self.wins[k];
                w.sync_order();
                w.invalidate_content();
                w.place(&self.g);
                self.render(k);
            }
        }
        self.save();
    }

    fn show_toast(&mut self, p: alloc::boxed::Box<Popup>) {
        self.open_slot(Slot::Toast, p);
    }
}
