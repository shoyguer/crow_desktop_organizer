//! Mouse interaction and drag and drop (inside Crow and from Explorer).

use crate::actions::T_CARET;
use crate::app::*;
use crate::config::Mode;
use crate::ffi::*;
use crate::folder::{Drag, EditTarget, Hit};
use crate::gfx::Canvas;
use crate::store;
use crate::util::*;
use alloc::vec::Vec;

pub const T_GHOST: usize = 11;
/// Posted to the host window to handle a drop after Explorer's drag loop ends.
pub const WM_CROW_DROP: u32 = WM_USER + 0x44;

/// Diagonal resize cursor that matches a corner.
fn corner_cursor(c: u8) -> usize {
    if c == 0 || c == 3 { IDC_SIZENWSE } else { IDC_SIZENESW }
}

fn track_leave(h: HWND) {
    let mut t = TRACKMOUSEEVENT { cbSize: core::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
    unsafe { TrackMouseEvent(&mut t) };
}

/// A drop from Explorer waiting to be processed.
pub struct PendingDrop {
    pub folder: u32,
    pub at: i32,
    pub files: Vec<WString>,
}

impl App {
    fn screen(&self, i: usize, p: POINT) -> POINT {
        let w = &self.wins[i].win;
        POINT { x: p.x + w.left, y: p.y + w.top }
    }

    fn on_enter(&mut self, i: usize, sp: POINT) {
        let hwnd = self.wins[i].hwnd;
        self.wins[i].mouse_in = true;
        track_leave(hwnd);
        unsafe { KillTimer(hwnd, T_CLOSE) };
        let now = now_ms();
        let f = &mut self.wins[i];
        f.enter_t = now;
        f.last_move = (sp.x, sp.y, now);
        f.speed = 1.0;
        if f.cfg.mode == Mode::Hover && f.target == 0.0 && f.drag == Drag::None {
            // Get icons and text ready while we decide whether the user wants to open it.
            f.prewarm(&self.g, &mut self.fonts);
            unsafe { SetTimer(hwnd, T_HOVER, 15, 0) };
        }
    }

    pub fn on_move(&mut self, i: usize, p: POINT) {
        let sp = self.screen(i, p);
        if !self.wins[i].mouse_in {
            self.on_enter(i, sp);
        }
        {
            // pointer speed in px/ms, smoothed, for hover intent
            let f = &mut self.wins[i];
            let now = now_ms();
            let (lx, ly, lt) = f.last_move;
            let dt = (now - lt).max(1.0) as f32;
            let d = sqrt(((sp.x - lx) * (sp.x - lx) + (sp.y - ly) * (sp.y - ly)) as f32);
            f.speed = f.speed * 0.5 + (d / dt) * 0.5;
            f.last_move = (sp.x, sp.y, now);
        }
        if self.ghost != 0 {
            self.check_ghost();
        }
        let hwnd = self.wins[i].hwnd;
        match self.wins[i].drag {
            Drag::Pending(hit, start) => {
                let (dx, dy) = unsafe { (GetSystemMetrics(SM_CXDRAG), GetSystemMetrics(SM_CYDRAG)) };
                if (sp.x - start.x).abs() <= dx && (sp.y - start.y).abs() <= dy {
                    return;
                }
                let f = &mut self.wins[i];
                match hit {
                    Hit::Icon | Hit::Header | Hit::Title if !f.cfg.locked && f.edit.is_none() => {
                        unsafe { KillTimer(hwnd, T_HOVER) };
                        if f.cfg.mode == Mode::Hover {
                            // Like a desktop icon: the folder stays put (closed, if it was
                            // open) and a see-through copy follows the pointer.
                            f.drag = Drag::Place;
                            if f.target > 0.0 {
                                self.collapse(i);
                                self.render(i);
                            }
                            self.make_folder_ghost(i, start);
                            self.move_ghost(sp);
                        } else {
                            // panels move live, like a window dragged by its title bar
                            f.drag = Drag::Move(start, POINT { x: f.cfg.x, y: f.cfg.y });
                        }
                    }
                    Hit::Grip(c) => {
                        // start from what's on screen, so nothing jumps
                        let l = f.layout(&self.g);
                        f.cfg.columns = l.cols;
                        f.cfg.rows = l.rows_vis;
                        f.drag = Drag::Resize(c, start, f.panel);
                        if f.cfg.mode == Mode::Panel {
                            f.anchor = (c & 1 == 0) as u8 | ((c & 2 == 0) as u8) << 1;
                        }
                        unsafe { KillTimer(hwnd, T_CLOSE) };
                        self.relayout(i);
                    }
                    Hit::Item(j) if f.edit.is_none() => {
                        f.drag = Drag::Item(j);
                        f.press = -1;
                        self.drag_src = Some((f.cfg.id, j));
                        self.make_ghost(i, j);
                        self.move_ghost(sp);
                        self.render(i);
                    }
                    _ => f.drag = Drag::None,
                }
            }
            Drag::Move(start, orig) => {
                let nx = self.snap(orig.x + sp.x - start.x);
                let ny = self.snap(orig.y + sp.y - start.y);
                let f = &mut self.wins[i];
                if nx != f.cfg.x || ny != f.cfg.y {
                    let (ddx, ddy) = (nx - f.cfg.x, ny - f.cfg.y);
                    f.cfg.x = nx;
                    f.cfg.y = ny;
                    for r in [&mut f.icon_box, &mut f.panel, &mut f.win] {
                        r.left += ddx;
                        r.right += ddx;
                        r.top += ddy;
                        r.bottom += ddy;
                    }
                    unsafe {
                        SetWindowPos(f.hwnd, 0, f.win.left, f.win.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                    }
                    crate::blur::restack(f);
                }
            }
            Drag::Resize(c, start, r0) => {
                // The size snaps to whole cells, switching halfway through each one.
                let f = &mut self.wins[i];
                let l = f.layout(&self.g);
                let (dx, dy) = (sp.x - start.x, sp.y - start.y);
                // a folder grows on both sides of its icon, so its edge moves half as fast
                let k = if f.cfg.mode == Mode::Hover { 2 } else { 1 };
                let w = (r0.right - r0.left) + if c & 1 != 0 { dx } else { -dx } * k;
                let h = (r0.bottom - r0.top) + if c & 2 != 0 { dy } else { -dy };
                // never past the edge of the screen
                let wa = crate::popup::work_area(POINT { x: (r0.left + r0.right) / 2, y: r0.top });
                let m = (8.0 * f.sc) as i32;
                let room_w = if k == 2 { wa.right - wa.left - m * 2 } else if c & 1 != 0 { wa.right - r0.left } else { r0.right - wa.left };
                // a panel grows toward the dragged corner, a folder away from its icon
                let down = if k == 2 { r0.top >= f.icon_box.top } else { c & 2 != 0 };
                let room_h = if down { wa.bottom - m - r0.top } else { r0.bottom - wa.top - m };
                let cols = ((w - l.pad * 2 + l.cell_w / 2) / l.cell_w).min((room_w - l.pad * 2) / l.cell_w).clamp(1, 16);
                let rows = ((h - l.body - l.pad + l.cell_h / 2) / l.cell_h).min((room_h - l.body - l.pad) / l.cell_h).clamp(1, 12);
                if cols != f.cfg.columns || rows != f.cfg.rows {
                    f.cfg.columns = cols;
                    f.cfg.rows = rows;
                    if f.cfg.mode == Mode::Panel {
                        // the opposite corner stays where it is
                        if c & 1 == 0 {
                            f.cfg.x = r0.right - (cols * l.cell_w + l.pad * 2);
                        }
                        if c & 2 == 0 {
                            f.cfg.y = r0.bottom - (l.body + rows * l.cell_h + l.pad);
                        }
                    }
                    self.relayout(i);
                }
            }
            Drag::Thumb(grab) => {
                let f = &mut self.wins[i];
                let l = f.layout(&self.g);
                f.drag_thumb(&l, (p.y - grab) as f32);
                f.hover = -1;
                self.render(i);
            }
            Drag::Item(_) => self.drag_item_move(sp),
            Drag::Place => self.move_ghost(sp),
            Drag::EditSelect => {
                let f = &mut self.wins[i];
                if let Some((t, _)) = f.edit {
                    let font = self.fonts.get(&self.g.font, f.edit_font_px(&self.g, t), crate::folder::edit_weight(t));
                    let fx = f.edit_rect(&self.g, t).0 + f.edit_pad();
                    if let Some((_, ed)) = f.edit.as_mut() {
                        ed.caret = ed.hit(font, fx, p.x as f32);
                    }
                    self.render(i);
                }
            }
            Drag::None => {
                let h = self.wins[i].hit(&self.g, p);
                let hv = if let Hit::Item(j) = h { j as i32 } else { -1 };
                let in_header = matches!(h, Hit::Header | Hit::Title | Hit::Gear | Hit::Chevron);
                let gear_hot = h == Hit::Gear;
                let chev_hot = h == Hit::Chevron;
                let grip_hot = matches!(h, Hit::Grip(_));
                let sb_hot = h == Hit::Scroll;
                let grip_near = self.wins[i].near_grip(p);
                let open = self.popup_open_for(self.wins[i].cfg.id);
                let f = &mut self.wins[i];
                let gear_on = in_header || open;
                let changed = hv != f.hover || gear_hot != f.gear_hot || gear_on != f.gear_on
                    || chev_hot != f.chev_hot || grip_hot != f.grip_hot || grip_near != f.grip_near || sb_hot != f.sb_hot;
                f.hover = hv;
                f.gear_hot = gear_hot;
                f.chev_hot = chev_hot;
                f.grip_hot = grip_hot;
                f.grip_near = grip_near;
                f.sb_hot = sb_hot;
                f.gear_on = gear_on;
                if changed && !f.animating() {
                    self.render(i);
                }
            }
        }
    }

    pub fn on_leave(&mut self, i: usize) {
        let open = self.popup_open_for(self.wins[i].cfg.id);
        let f = &mut self.wins[i];
        f.mouse_in = false;
        let hwnd = f.hwnd;
        unsafe { KillTimer(hwnd, T_HOVER) };
        if f.drag != Drag::None {
            return;
        }
        let rerender = f.hover != -1 || f.cfg.mode == Mode::Panel || f.gear_hot;
        f.hover = -1;
        f.gear_hot = false;
        f.chev_hot = false;
        f.grip_hot = false;
        f.grip_near = -1;
        f.sb_hot = false;
        f.gear_on = open;
        if f.cfg.mode == Mode::Hover && f.target > 0.0 && !open && f.edit.is_none() && !f.filtering() {
            unsafe { SetTimer(hwnd, T_CLOSE, self.g.close_delay.max(1), 0) };
        }
        if rerender && !f.animating() {
            self.render(i);
        }
    }

    pub fn on_timer(&mut self, i: usize, id: usize) {
        let hwnd = self.wins[i].hwnd;
        if id == T_CARET {
            if self.wins[i].edit.is_some() {
                self.render(i);
            } else {
                unsafe { KillTimer(hwnd, T_CARET) };
            }
            return;
        }
        unsafe { KillTimer(hwnd, id) };
        match id {
            T_HOVER => {
                // Hover intent: open as soon as the pointer settles on the folder,
                // or after the configured delay at the latest.
                let f = &self.wins[i];
                if !f.mouse_in || f.drag != Drag::None || f.target > 0.0 {
                    return;
                }
                let c = cursor();
                if !in_rect(&f.icon_box, c) {
                    return;
                }
                let waited = (now_ms() - f.enter_t) as f32;
                let still = (now_ms() - f.last_move.2) as f32 > 30.0;
                let slow = f.speed < 0.18 || still;
                if (waited >= 35.0 && slow) || waited >= self.g.hover_delay as f32 {
                    self.expand(i);
                } else {
                    unsafe { SetTimer(hwnd, T_HOVER, 15, 0) };
                }
            }
            T_CLOSE => {
                let open = self.popup_open_for(self.wins[i].cfg.id);
                let f = &self.wins[i];
                let c = cursor();
                let inside = in_rect(&f.panel, c) || in_rect(&f.icon_box, c);
                if !inside && f.drag == Drag::None && !open && f.edit.is_none() && !f.filtering() && self.drag_src.is_none() {
                    self.collapse(i);
                } else if !inside {
                    unsafe { SetTimer(hwnd, T_CLOSE, self.g.close_delay.max(1), 0) };
                }
            }
            T_SPRING => {
                if self.spring == self.wins[i].cfg.id {
                    // dragging something over a rolled up panel opens it
                    if self.wins[i].cfg.mode == Mode::Panel && self.wins[i].cfg.collapsed {
                        self.toggle_collapse(i);
                    } else {
                        self.expand(i);
                    }
                }
            }
            _ => {}
        }
    }

    pub fn on_down(&mut self, i: usize, p: POINT) {
        let sp = self.screen(i, p);
        let h = self.wins[i].hit(&self.g, p);
        // Folder windows never take activation, so a click on them has to close
        // an open popup by hand (the gear button toggles it instead).
        if self.popup.is_some() && h != Hit::Gear {
            self.close_popup(true);
        }
        // while renaming, a click inside the field moves the caret, anywhere else saves
        if let Some((t, _)) = self.wins[i].edit {
            let (fx, fy, fw, fh) = self.wins[i].edit_rect(&self.g, t);
            let (x, y) = (p.x as f32, p.y as f32);
            if x >= fx && x < fx + fw && y >= fy && y < fy + fh {
                let f = &mut self.wins[i];
                let font = self.fonts.get(&self.g.font, f.edit_font_px(&self.g, t), crate::folder::edit_weight(t));
                let pad = f.edit_pad();
                if let Some((_, ed)) = f.edit.as_mut() {
                    let at = ed.hit(font, fx + pad, x);
                    ed.caret = at;
                    if unsafe { GetKeyState(VK_SHIFT) } >= 0 {
                        ed.anchor = at;
                    }
                    ed.stamp = now_ms();
                }
                f.drag = Drag::EditSelect;
                unsafe { SetCapture(f.hwnd) };
                self.render(i);
                return;
            }
            self.commit_edit(i, true);
        }
        let f = &mut self.wins[i];
        if h == Hit::Scroll {
            // grab the thumb where it was pressed, or bring its middle to the pointer
            let l = f.layout(&self.g);
            if let Some((_, _, _, ty, th)) = f.thumb(&l) {
                let y = p.y as f32;
                let grab = if y >= ty && y < ty + th { y - ty } else { th / 2.0 };
                f.drag = Drag::Thumb(grab as i32);
                f.drag_thumb(&l, y - grab);
                unsafe { SetCapture(f.hwnd) };
                self.render(i);
                return;
            }
        }
        // A click selects, like on the desktop. Ctrl adds or removes one and
        // Shift selects a range. Opening takes a double click.
        match h {
            Hit::Item(j) => {
                let ctrl = unsafe { GetKeyState(VK_CONTROL) } < 0;
                let shift = unsafe { GetKeyState(VK_SHIFT) } < 0;
                self.own_selection(i);
                let f = &mut self.wins[i];
                let was = f.is_sel(j);
                f.click = was as u8 | (ctrl as u8) << 1 | (shift as u8) << 2;
                if shift {
                    f.select_range(j);
                } else if ctrl {
                    if !was {
                        f.toggle_sel(j);
                    }
                } else if !was {
                    f.select_only(j);
                }
                self.take_keys(i);
            }
            Hit::Panel => self.take_keys(i),
            _ => {}
        }
        let f = &mut self.wins[i];
        f.drag = Drag::Pending(h, sp);
        if let Hit::Item(j) = h {
            f.press = j as i32;
        }
        unsafe { SetCapture(f.hwnd) };
        self.render(i);
    }

    /// Only one folder has selected shortcuts at a time.
    fn own_selection(&mut self, i: usize) {
        for k in 0..self.wins.len() {
            if k != i && self.wins[k].clear_sel() {
                self.render(k);
            }
        }
    }

    /// Clears every selection and filter, when something outside Crow takes over.
    pub fn unselect_all(&mut self) {
        for k in 0..self.wins.len() {
            let had = self.wins[k].clear_sel();
            if self.wins[k].filtering() {
                self.wins[k].filter.clear();
                self.wins[k].refilter();
                self.relayout(k);
            } else if had {
                self.render(k);
            }
        }
    }

    /// Gives folder `i` the keyboard: typing filters it and the arrow keys move the selection.
    pub fn take_keys(&mut self, i: usize) {
        let f = &mut self.wins[i];
        if f.has_keys {
            return;
        }
        f.has_keys = true;
        let h = f.hwnd;
        unsafe {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            SetWindowLongPtrW(h, GWL_EXSTYLE, (ex & !WS_EX_NOACTIVATE) as isize);
            SetForegroundWindow(h);
            SetFocus(h);
        }
        // a panel stays on the desktop layer while it has the keyboard
        if self.wins[i].cfg.mode == Mode::Panel {
            self.sink(h);
        }
    }

    /// Folder `i` lost the keyboard to window `to`.
    pub fn drop_keys(&mut self, i: usize, to: HWND) {
        let f = &mut self.wins[i];
        if !f.has_keys {
            return;
        }
        f.has_keys = false;
        let h = f.hwnd;
        unsafe {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            SetWindowLongPtrW(h, GWL_EXSTYLE, (ex | WS_EX_NOACTIVATE) as isize);
        }
        // the filter stays while a Crow menu or popover is open on it
        if !self.is_ours(to) && self.wins[i].filtering() {
            let f = &mut self.wins[i];
            f.filter.clear();
            f.refilter();
            self.relayout(i);
        }
        if self.wins[i].cfg.mode == Mode::Panel {
            self.sink(h);
        }
        self.close_if_abandoned();
    }

    pub fn on_up(&mut self, i: usize, p: POINT) {
        let sp = self.screen(i, p);
        let drag = self.wins[i].drag;
        self.wins[i].drag = Drag::None;
        let press = self.wins[i].press;
        self.wins[i].press = -1;
        unsafe { ReleaseCapture() };
        match drag {
            Drag::Pending(hit, _) => {
                let now = self.wins[i].hit(&self.g, p);
                match (hit, now) {
                    (Hit::Item(a), Hit::Item(b)) if a == b && press == a as i32 => {
                        // a plain click on a selected shortcut keeps only that one, Ctrl takes it out
                        let f = &mut self.wins[i];
                        let c = f.click;
                        if c & 1 != 0 && c & 4 == 0 {
                            if c & 2 != 0 {
                                f.toggle_sel(a);
                            } else {
                                f.select_only(a);
                            }
                        }
                    }
                    (Hit::Panel, Hit::Panel) => {
                        if unsafe { GetKeyState(VK_CONTROL) } >= 0 {
                            self.wins[i].clear_sel();
                        }
                    }
                    (Hit::Icon, Hit::Icon) => {
                        if self.wins[i].target == 0.0 {
                            unsafe { KillTimer(self.wins[i].hwnd, T_HOVER) };
                            self.expand(i);
                        } else if self.wins[i].cfg.mode == Mode::Hover {
                            self.collapse(i);
                        }
                    }
                    (Hit::Title, Hit::Title) => {
                        self.start_edit(i, EditTarget::Title, Some(p.x));
                        return;
                    }
                    (Hit::Chevron, Hit::Chevron) => self.toggle_collapse(i),
                    (Hit::Gear, Hit::Gear) => {
                        if self.popup_open_for(self.wins[i].cfg.id) {
                            self.close_popup(true);
                        } else {
                            self.open_settings(i);
                        }
                    }
                    _ => {}
                }
                self.render(i);
            }
            Drag::Move(..) => self.save(),
            Drag::Resize(..) => {
                // a folder fits its shortcuts again, up to the new size
                if !self.wins[i].resizing_card() {
                    self.wins[i].anchor = 0;
                }
                self.relayout(i);
                self.save();
            }
            Drag::Thumb(_) => self.render(i),
            Drag::Place => {
                let at = POINT { x: sp.x + self.ghost_off.x, y: sp.y + self.ghost_off.y };
                self.destroy_ghost();
                self.drop_folder(i, at);
                // The pointer now rests on the folder it just dropped. That is not
                // a visit meant to open it, so only a fresh one will.
                let f = &mut self.wins[i];
                if in_rect(&f.icon_box, cursor()) {
                    f.mouse_in = true;
                    track_leave(f.hwnd);
                }
            }
            Drag::Item(j) => self.drag_item_drop(i, j, sp),
            Drag::EditSelect | Drag::None => {}
        }
        self.close_if_abandoned();
    }

    /// A hover folder that is open while the pointer is elsewhere (for example
    /// after a drag ended outside it) closes after the usual delay.
    pub fn close_if_abandoned(&mut self) {
        let c = cursor();
        for k in 0..self.wins.len() {
            let open = self.popup_open_for(self.wins[k].cfg.id);
            let f = &self.wins[k];
            if f.cfg.mode == Mode::Hover && f.target > 0.0 && f.edit.is_none() && !open && f.drag == Drag::None
                && !f.filtering() && !in_rect(&f.panel, c) && !in_rect(&f.icon_box, c)
            {
                unsafe { SetTimer(f.hwnd, T_CLOSE, self.g.close_delay.max(1), 0) };
            }
        }
    }

    pub fn on_dbl(&mut self, i: usize, p: POINT) {
        if let Some((t, _)) = self.wins[i].edit {
            let (fx, ..) = self.wins[i].edit_rect(&self.g, t);
            let f = &mut self.wins[i];
            let font = self.fonts.get(&self.g.font, f.edit_font_px(&self.g, t), crate::folder::edit_weight(t));
            let pad = f.edit_pad();
            if let Some((_, ed)) = f.edit.as_mut() {
                let at = ed.hit(font, fx + pad, p.x as f32);
                ed.select_word(at);
            }
            self.render(i);
            return;
        }
        let h = self.wins[i].hit(&self.g, p);
        // double-clicking a panel header rolls it up or down
        if self.wins[i].cfg.mode == Mode::Panel && h == Hit::Header {
            self.toggle_collapse(i);
            return;
        }
        // double-clicking a shortcut opens it, or all the selected ones
        if let Hit::Item(j) = h {
            if self.wins[i].edit.is_none() {
                let t = self.targets(i, j);
                self.wins[i].drag = Drag::None;
                self.wins[i].press = -1;
                self.open_items(i, &t);
                return;
            }
        }
        self.on_down(i, p);
    }

    pub fn on_right(&mut self, i: usize, p: POINT) {
        if self.wins[i].edit.is_some() {
            self.commit_edit(i, true);
        }
        let item = match self.wins[i].hit(&self.g, p) {
            Hit::Item(j) => Some(j),
            _ => None,
        };
        if let Some(j) = item {
            if !self.wins[i].is_sel(j) {
                self.own_selection(i);
                self.wins[i].select_only(j);
                self.render(i);
            }
        }
        let sp = self.screen(i, p);
        self.open_menu(i, item, sp);
    }

    pub fn on_capture_lost(&mut self, i: usize) {
        // Mouse capture was lost, for example by Alt+Tab during a drag, so cancel cleanly
        match self.wins[i].drag {
            Drag::Item(_) => {
                self.wins[i].drag = Drag::None;
                self.end_item_drag();
                self.render(i);
            }
            Drag::Move(..) => {
                self.wins[i].drag = Drag::None;
                self.save();
            }
            Drag::Resize(..) => {
                self.wins[i].drag = Drag::None;
                self.relayout(i);
                self.save();
            }
            Drag::Thumb(_) => {
                self.wins[i].drag = Drag::None;
                self.render(i);
            }
            Drag::Place => {
                self.wins[i].drag = Drag::None;
                self.destroy_ghost();
            }
            Drag::EditSelect => self.wins[i].drag = Drag::None,
            _ => {}
        }
        self.close_if_abandoned();
    }

    pub fn on_wheel(&mut self, i: usize, delta: i32) {
        let f = &mut self.wins[i];
        if !f.expanded() {
            return;
        }
        let l = f.layout(&self.g);
        let max = (l.rows_total - l.rows_vis).max(0) as f32;
        // one row per wheel notch, and touchpads scroll by fractions of a row
        let t = clamp(f.scroll_target - delta as f32 / 120.0, 0.0, max);
        if t != f.scroll_target {
            f.scroll_target = t;
            f.hover = -1;
        }
    }

    /// A finger touched the folder. Over scrollable shortcuts it may become a scroll.
    pub fn touch_down(&mut self, i: usize, sp: POINT) {
        let f = &mut self.wins[i];
        f.pan = None;
        if !f.expanded() || f.rolled() {
            return;
        }
        let l = f.layout(&self.g);
        let ry = sp.y - f.panel.top;
        if l.rows_total > l.rows_vis && in_rect(&f.panel, sp) && ry >= l.body && ry < l.body + l.rows_vis * l.cell_h {
            f.pan = Some(crate::uikit::Pan::new(sp.x, sp.y, f.scroll, 0));
        }
    }

    /// The finger moved. Returns true when Crow handled it as a scroll.
    pub fn touch_move(&mut self, i: usize, sp: POINT) -> bool {
        let slop = (10.0 * self.wins[i].sc) as i32;
        let f = &mut self.wins[i];
        let Some(pan) = f.pan.as_mut() else { return false };
        let Some(dy) = pan.update(sp.x, sp.y, slop) else { return pan.pending() };
        let s0 = pan.s0;
        let was = f.drag;
        let pressed = !matches!(was, Drag::None);
        let l = f.layout(&self.g);
        let max = (l.rows_total - l.rows_vis).max(0) as f32;
        f.scroll = clamp(s0 - dy / l.cell_h as f32, 0.0, max);
        f.scroll_target = f.scroll;
        f.hover = -1;
        f.press = -1;
        if pressed {
            // the press turned into a scroll, so it no longer opens or drags anything
            f.drag = Drag::None;
            unsafe { ReleaseCapture() };
            if matches!(was, Drag::Item(_)) {
                self.end_item_drag();
            }
        }
        self.render(i);
        true
    }

    /// The finger lifted. After a scroll the content glides on for a moment.
    pub fn touch_up(&mut self, i: usize) -> bool {
        let f = &mut self.wins[i];
        let Some(pan) = f.pan.take() else { return false };
        if !pan.on {
            return false;
        }
        let l = f.layout(&self.g);
        let max = (l.rows_total - l.rows_vis).max(0) as f32;
        f.scroll_target = clamp(f.scroll - pan.vel * 260.0 / l.cell_h as f32, 0.0, max);
        f.drag = Drag::None;
        f.press = -1;
        unsafe { ReleaseCapture() };
        self.render(i);
        self.close_if_abandoned();
        true
    }

    pub fn on_cursor(&mut self, i: usize) -> bool {
        let f = &self.wins[i];
        let c = cursor();
        let p = POINT { x: c.x - f.win.left, y: c.y - f.win.top };
        if let Some((t, _)) = f.edit {
            let (fx, fy, fw, fh) = f.edit_rect(&self.g, t);
            let (x, y) = (p.x as f32, p.y as f32);
            if x >= fx && x < fx + fw && y >= fy && y < fy + fh {
                unsafe { SetCursor(LoadCursorW(0, IDC_IBEAM)) };
                return true;
            }
        }
        let id = match f.drag {
            Drag::Move(..) => IDC_SIZEALL,
            Drag::Place => IDC_ARROW,
            Drag::Resize(c, ..) => corner_cursor(c),
            Drag::Thumb(_) => IDC_ARROW,
            Drag::EditSelect => IDC_IBEAM,
            _ => match f.hit(&self.g, p) {
                Hit::Item(_) | Hit::Gear | Hit::Chevron => IDC_HAND,
                Hit::Title => IDC_IBEAM,
                Hit::Grip(c) => corner_cursor(c),
                _ => IDC_ARROW,
            },
        };
        unsafe { SetCursor(LoadCursorW(0, id)) };
        true
    }

    pub fn on_dpi(&mut self, i: usize, dpi: u32) {
        let f = &mut self.wins[i];
        f.sc = dpi.max(96) as f32 / 96.0;
        f.invalidate_content();
        f.place(&self.g);
        self.render(i);
    }

    // ------------------------------------------------------ item drag
    fn make_ghost(&mut self, i: usize, j: usize) {
        self.destroy_ghost();
        let Some((px, s)) = self.wins[i].icon_copy(&self.g, j) else { return };
        let sc = self.wins[i].sc;
        let pad = (12.0 * sc) as i32;
        let size = (s as f32 * 1.12) as i32;
        let dim = size + pad * 2;
        let Some(mut cv) = Canvas::dib(dim, dim) else { return };
        self.ghost_off = POINT { x: -dim / 2, y: -dim / 2 };
        self.ghost_alpha = 255;
        cv.clear(0);
        cv.rrect(pad as f32, pad as f32 + 4.0 * sc, size as f32, size as f32, size as f32 * 0.25, 0x60000000, 0x60000000, 255, 10.0 * sc);
        cv.blit(&px, s, s, pad as f32, pad as f32, size as f32, size as f32, 235);
        // how many are moving, when it's more than one
        let n = if self.wins[i].is_sel(j) { self.wins[i].sel.len() } else { 1 };
        if n > 1 {
            let mut t = alloc::string::String::new();
            fmt_int(n as i64, &mut t);
            let f = self.fonts.get(&self.g.font, (12.0 * sc) as i32, FW_SEMIBOLD);
            let m = crate::text::render(&to_w(&t), f, (60.0 * sc) as i32, 1, false);
            let d = (m.w as f32 + 12.0 * sc).max(22.0 * sc);
            let (bx, by) = (dim as f32 - d - 2.0 * sc, 2.0 * sc);
            let acc = crate::uikit::ACCENT;
            cv.rrect(bx, by, d, 22.0 * sc, 11.0 * sc, acc, acc, 255, 1.0);
            cv.mask(&m.a, m.w, m.h, (bx + (d - m.w as f32) / 2.0) as i32, (by + (22.0 * sc - m.h as f32) / 2.0) as i32, crate::gfx::pm(0xFF16171A, 255));
        }
        unsafe {
            let inst = GetModuleHandleW(core::ptr::null());
            self.ghost = CreateWindowExW(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                w!("CrowFolder").as_ptr(), core::ptr::null(), WS_POPUP, 0, 0, dim, dim, 0, 0, inst, core::ptr::null());
            // safety net: the ghost never outlives the mouse button
            SetTimer(self.msg, T_GHOST, 100, 0);
        }
        self.ghost_cv = Some(cv);
    }

    /// The see-through copy of a folder icon that follows the pointer while it
    /// is moved. It keeps the spot where the icon was grabbed under the
    /// pointer, or centers on it when the drag started on the open panel.
    fn make_folder_ghost(&mut self, i: usize, start: POINT) {
        self.destroy_ghost();
        let Some(cv) = self.wins[i].ghost(&self.g, &mut self.fonts) else { return };
        let b = self.wins[i].icon_box;
        self.ghost_off = if in_rect(&b, start) {
            POINT { x: b.left - start.x, y: b.top - start.y }
        } else {
            POINT { x: -cv.w / 2, y: -cv.h / 2 }
        };
        self.ghost_alpha = 150;
        unsafe {
            let inst = GetModuleHandleW(core::ptr::null());
            self.ghost = CreateWindowExW(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                w!("CrowFolder").as_ptr(), core::ptr::null(), WS_POPUP, 0, 0, cv.w, cv.h, 0, 0, inst, core::ptr::null());
            SetTimer(self.msg, T_GHOST, 100, 0);
        }
        self.ghost_cv = Some(cv);
    }

    /// Puts a moved folder icon where it was dropped. When Windows aligns the
    /// desktop icons to a grid, the folder takes the nearest cell of that same
    /// grid so it lines up with the icons around it. Holding Shift places it freely.
    fn drop_folder(&mut self, i: usize, at: POINT) {
        let (x, y) = self.snap_icon(i, at);
        let f = &mut self.wins[i];
        if (x, y) == (f.cfg.x, f.cfg.y) {
            return;
        }
        f.cfg.x = x;
        f.cfg.y = y;
        f.place(&self.g);
        self.render(i);
        self.save();
    }

    fn snap_icon(&self, i: usize, at: POINT) -> (i32, i32) {
        if unsafe { GetKeyState(VK_SHIFT) } < 0 {
            return (at.x, at.y);
        }
        let Some((cw, ch)) = crate::desk::icon_grid() else { return (self.snap(at.x), self.snap(at.y)) };
        let b = &self.wins[i].icon_box;
        let (bw, bh) = (b.right - b.left, b.bottom - b.top);
        let mut mi = MONITORINFO { cbSize: core::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe { GetMonitorInfoW(MonitorFromPoint(POINT { x: at.x + bw / 2, y: at.y + bh / 2 }, MONITOR_DEFAULTTONEAREST), &mut mi) };
        let wa = mi.rcWork;
        // nearest cell by the icon's center across, and by its top edge down
        let col = round((at.x + bw / 2 - wa.left - cw / 2) as f32 / cw as f32).max(0.0) as i32;
        let row = round((at.y - wa.top) as f32 / ch as f32).max(0.0) as i32;
        (wa.left + col * cw + cw / 2 - bw / 2, wa.top + row * ch)
    }

    fn destroy_ghost(&mut self) {
        if self.ghost != 0 {
            unsafe {
                DestroyWindow(self.ghost);
                KillTimer(self.msg, T_GHOST);
            }
            self.ghost = 0;
        }
        self.ghost_cv = None;
    }

    /// Cancels a drag whose mouse button is no longer held, wherever it was released.
    pub fn check_ghost(&mut self) {
        if self.ghost == 0 {
            unsafe { KillTimer(self.msg, T_GHOST) };
            return;
        }
        // Esc cancels a drag, as it does on the desktop
        let held = unsafe { GetAsyncKeyState(VK_LBUTTON) } as u16 & 0x8000 != 0;
        let esc = unsafe { GetAsyncKeyState(VK_ESCAPE as i32) } as u16 & 0x8000 != 0;
        if held && !esc {
            return;
        }
        for k in 0..self.wins.len() {
            if matches!(self.wins[k].drag, Drag::Item(_) | Drag::Place) {
                self.wins[k].drag = Drag::None;
                unsafe { ReleaseCapture() };
                self.render(k);
            }
        }
        self.end_item_drag();
    }

    fn move_ghost(&mut self, sp: POINT) {
        let Some(cv) = &self.ghost_cv else { return };
        unsafe {
            let pos = POINT { x: sp.x + self.ghost_off.x, y: sp.y + self.ghost_off.y };
            let size = SIZE { cx: cv.w, cy: cv.h };
            let src = POINT::default();
            let bf = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: self.ghost_alpha, AlphaFormat: AC_SRC_ALPHA };
            UpdateLayeredWindow(self.ghost, 0, &pos, &size, cv.dc, &src, 0, &bf, ULW_ALPHA);
            ShowWindow(self.ghost, SW_SHOWNOACTIVATE);
        }
    }

    /// Updates drop-target highlighting for whatever is under `sp`.
    fn mark_target(&mut self, sp: POINT, src: Option<usize>) -> Option<usize> {
        let t = self.folder_at(sp);
        for k in 0..self.wins.len() {
            let w = &mut self.wins[k];
            let is_t = Some(k) == t;
            let open = w.expanded() && ((w.cfg.mode == Mode::Panel && !w.rolled()) || w.target > 0.5);
            let dh = is_t && !open && Some(k) != src;
            let ins = if is_t && open && in_rect(&w.panel, sp) && !w.filtering() {
                let l = w.layout(&self.g);
                let rel = POINT { x: sp.x - w.win.left, y: sp.y - w.win.top };
                w.item_at(&l, rel, true).map_or(-1, |v| v as i32)
            } else {
                -1
            };
            if dh != w.drop_hover || ins != w.insert_at {
                if dh && !w.drop_hover && (w.cfg.mode == Mode::Hover || w.cfg.collapsed) {
                    self.spring = w.cfg.id;
                    unsafe { SetTimer(w.hwnd, T_SPRING, 550, 0) };
                }
                w.drop_hover = dh;
                w.insert_at = ins;
                if !w.animating() {
                    self.render(k);
                }
            }
        }
        if t.is_none() || t.map(|k| !self.wins[k].drop_hover).unwrap_or(true) {
            if t.map(|k| self.wins[k].cfg.id) != Some(self.spring) {
                self.spring = 0;
            }
        }
        t
    }

    fn drag_item_move(&mut self, sp: POINT) {
        self.move_ghost(sp);
        let src = self.drag_src.and_then(|(id, _)| self.by_id(id));
        self.mark_target(sp, src);
    }

    fn end_item_drag(&mut self) {
        self.destroy_ghost();
        self.drag_src = None;
        self.spring = 0;
        self.clear_drop_marks();
    }

    fn drag_item_drop(&mut self, i: usize, j: usize, sp: POINT) {
        let t = self.folder_at(sp);
        let ins = t.map(|k| self.wins[k].insert_at).unwrap_or(-1);
        self.end_item_drag();
        if j >= self.wins[i].items.len() {
            return;
        }
        let js = self.targets(i, j);
        match t {
            Some(k) if k == i => {
                if ins >= 0 {
                    self.reorder_items(i, &js, ins as usize);
                    self.wins[i].place(&self.g);
                    self.render(i);
                    self.save();
                }
            }
            Some(k) => self.move_items(i, &js, k, (ins >= 0).then_some(ins as usize)),
            None => self.export_items(i, &js),
        }
    }

    // ------------------------------------------------------ OLE (Explorer)
    pub fn ole_enter(&mut self, files: Vec<WString>, pt: POINT, allowed: u32) -> u32 {
        self.ole_files = files;
        self.ole_over(pt, allowed)
    }

    pub fn ole_over(&mut self, pt: POINT, allowed: u32) -> u32 {
        if self.ole_files.is_empty() {
            return DROPEFFECT_NONE;
        }
        if self.mark_target(pt, None).is_none() {
            return DROPEFFECT_NONE;
        }
        let want = if self.ole_files.iter().all(|f| store::moves_in(f)) { DROPEFFECT_MOVE } else { DROPEFFECT_LINK };
        for e in [want, DROPEFFECT_MOVE, DROPEFFECT_COPY, DROPEFFECT_LINK] {
            if allowed & e != 0 {
                return e;
            }
        }
        DROPEFFECT_NONE
    }

    pub fn ole_leave(&mut self) {
        self.ole_files.clear();
        self.spring = 0;
        self.clear_drop_marks();
        self.schedule_close_all();
    }

    /// Records the drop and returns right away so Explorer's drag loop (and
    /// its drag image) ends immediately. The files are moved a moment later.
    pub fn ole_drop(&mut self, pt: POINT) -> u32 {
        let files = core::mem::take(&mut self.ole_files);
        let t = self.folder_at(pt);
        let at = t.map(|k| self.wins[k].insert_at).unwrap_or(-1);
        self.spring = 0;
        self.clear_drop_marks();
        let Some(k) = t else { return DROPEFFECT_NONE };
        self.pending_drop = Some(PendingDrop { folder: self.wins[k].cfg.id, at, files });
        unsafe { PostMessageW(self.msg, WM_CROW_DROP, 0, 0) };
        DROPEFFECT_NONE
    }

    /// Moves dropped shortcuts in. Shortcuts on the shared (public) desktop can
    /// be moved once the installer has granted this user access to it.
    pub fn process_drop(&mut self) {
        let Some(d) = self.pending_drop.take() else { return };
        let Some(k) = self.by_id(d.folder) else { return };
        let dir = self.wins[k].dir.clone();
        let mut at = if d.at >= 0 { d.at as usize } else { self.wins[k].items.len() };
        let mut blocked: Vec<WString> = Vec::new();
        let mut names: Vec<WString> = Vec::new();
        for f in &d.files {
            match store::import(&dir, f) {
                store::Import::Done(name) => names.push(name),
                store::Import::NeedsAdmin => blocked.push(f.clone()),
                store::Import::Failed => {}
            }
        }
        // Without permission on the shared desktop (the installer grants it),
        // leave the item there and keep it reachable from the folder.
        for f in &blocked {
            if let Some(name) = store::fallback_in(&dir, f) {
                names.push(name);
            }
        }
        let w = &mut self.wins[k];
        for name in names {
            if let Some(old) = w.items.iter().position(|x| weq_ic(x, &name)) {
                w.items.remove(old);
                if old < at {
                    at -= 1;
                }
            }
            let a = at.min(w.items.len());
            w.items.insert(a, name);
            at = a + 1;
        }
        w.sync_order();
        w.invalidate_content();
        w.place(&self.g);
        self.render(k);
        self.save();
        self.schedule_close_all();
    }

    /// Hover folders opened by a drag close again unless the mouse is in them.
    fn schedule_close_all(&mut self) {
        for w in &self.wins {
            if w.cfg.mode == Mode::Hover && w.target > 0.0 && !w.mouse_in {
                unsafe { SetTimer(w.hwnd, T_CLOSE, self.g.close_delay.max(1), 0) };
            }
        }
    }
}
