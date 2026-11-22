//! Sorts new desktop items into folders. Each folder can have name patterns
//! like `*.url` or `steam`, and anything new on the desktop that matches one
//! moves in. Items that were already there stay put unless the user asks.

use crate::app::App;
use crate::ffi::*;
use crate::store;
use crate::undo::{say, say_n, Back, Step, Undo};
use crate::util::*;
use alloc::string::String;
use alloc::vec::Vec;

/// Host window timer that waits for the desktop to settle after a change.
pub const T_DESK: usize = 13;

/// `*` and `?` work as wildcards. A pattern without them matches anywhere in the name.
pub fn pattern_match(name: &str, pat: &str) -> bool {
    let low = |s: &str| s.chars().map(crate::uikit::fold).collect::<Vec<char>>();
    let (n, p) = (low(name), low(pat));
    if !p.iter().any(|&c| c == '*' || c == '?') {
        return crate::uikit::matches(name, pat);
    }
    // classic glob with backtracking to the last star
    let (mut i, mut j, mut star, mut mark) = (0usize, 0usize, usize::MAX, 0usize);
    while i < n.len() {
        if j < p.len() && (p[j] == '?' || p[j] == n[i]) {
            i += 1;
            j += 1;
        } else if j < p.len() && p[j] == '*' {
            star = j;
            mark = i;
            j += 1;
        } else if star != usize::MAX {
            j = star + 1;
            mark += 1;
            i = mark;
        } else {
            return false;
        }
    }
    p[j..].iter().all(|&c| c == '*')
}

/// Whether a file name matches any of the comma separated patterns.
pub fn rules_match(rules: &str, name: &str) -> bool {
    rules.split(',').map(|r| r.trim()).filter(|r| !r.is_empty()).any(|r| pattern_match(name, r))
}

/// Everything on the user's desktop and the shared one, as full paths.
fn desktop_items() -> Vec<WString> {
    let mut out = Vec::new();
    for d in [store::desktop_dir(), store::public_desktop()] {
        if d.is_empty() {
            continue;
        }
        for f in list_files(&d) {
            if !weq_ic(&f, w!("desktop.ini")) {
                out.push(wcat(&[&d, w!("\\"), &f]));
            }
        }
    }
    out
}

impl App {
    pub fn any_rules(&self) -> bool {
        self.wins.iter().any(|w| !w.cfg.rules.trim().is_empty())
    }

    /// Remembers a desktop item Crow put there, so it isn't sorted back in.
    pub fn desk_known_add(&mut self, path: &[u16]) {
        if let Some(k) = self.desk_known.as_mut() {
            k.push(trim_nul(path).to_vec());
        }
    }

    /// Takes note of what's on the desktop now, without sorting anything.
    pub fn desk_snapshot(&mut self) {
        if self.any_rules() {
            self.desk_known = Some(desktop_items());
        }
    }

    /// Something changed on a desktop. Sort once it has settled for a moment.
    pub fn desktop_changed(&mut self) {
        if self.any_rules() {
            unsafe { SetTimer(self.msg, T_DESK, 1500, 0) };
        }
    }

    /// Moves desktop items that match a folder's patterns into it. Only new
    /// items, unless `all` is set. Returns how many moved.
    pub fn sort_desktop(&mut self, all: bool) -> usize {
        unsafe { KillTimer(self.msg, T_DESK) };
        if !self.any_rules() {
            self.desk_known = None;
            return 0;
        }
        let cur = desktop_items();
        let known = match self.desk_known.replace(cur.clone()) {
            Some(k) => k,
            // the first look only takes note of what's there
            None if !all => return 0,
            None => Vec::new(),
        };
        let mut steps: Vec<Step> = Vec::new();
        let mut last = String::new();
        let mut touched: Vec<usize> = Vec::new();
        for p in cur.iter().filter(|p| all || !known.iter().any(|k| weq_ic(k, p))) {
            let name = from_w(file_name(p));
            let Some(k) = self.wins.iter().position(|w| rules_match(&w.cfg.rules, &name)) else { continue };
            let dir = self.wins[k].dir.clone();
            let got = match store::import(&dir, p) {
                store::Import::Done(n) => Some(n),
                store::Import::NeedsAdmin => store::fallback_in(&dir, p),
                store::Import::Failed => None,
            };
            let Some(n) = got else { continue };
            // a shortcut that had to stay where it was only gets its copy removed on undo
            let back = if exists(p) { Back::Drop } else { Back::Dir(parent_dir(p).to_vec()) };
            steps.push(Step { now: wcat(&[&dir, w!("\\"), &n]), back, name: file_name(p).to_vec() });
            let w = &mut self.wins[k];
            if !w.items.iter().any(|x| weq_ic(x, &n)) {
                w.items.push(n);
            }
            last = w.cfg.name.clone();
            if !touched.contains(&k) {
                touched.push(k);
            }
        }
        for &k in &touched {
            let w = &mut self.wins[k];
            w.sync_order();
            w.invalidate_content();
            w.place(&self.g);
            self.render(k);
        }
        let n = steps.len();
        if n > 0 {
            self.save();
            let text = if n == 1 { say("toast.sorted_one", &last) } else { say_n("toast.sorted_one", "toast.sorted_many", n) };
            self.remember(Undo { steps, folder: None }, text);
        }
        n
    }
}
