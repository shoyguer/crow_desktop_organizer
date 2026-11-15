//! Keeps our windows on the desktop layer, right above the window that hosts
//! the desktop icons and below every normal app window. On Win+D they move to
//! the top so they stay visible, and go back down when an app gets focus.

use crate::ffi::*;
use crate::util::*;

fn class_is(h: HWND, name: &[u16]) -> bool {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), 64) } as usize;
    weq_ic(&buf[..n], name)
}

/// The top-level window that contains SHELLDLL_DefView (Progman or a WorkerW).
pub fn host() -> HWND {
    unsafe {
        let prog = FindWindowW(w!("Progman").as_ptr(), core::ptr::null());
        if prog != 0 && FindWindowExW(prog, 0, w!("SHELLDLL_DefView").as_ptr(), core::ptr::null()) != 0 {
            return prog;
        }
        let mut w = 0;
        loop {
            w = FindWindowExW(0, w, w!("WorkerW").as_ptr(), core::ptr::null());
            if w == 0 {
                break;
            }
            if FindWindowExW(w, 0, w!("SHELLDLL_DefView").as_ptr(), core::ptr::null()) != 0 {
                return w;
            }
        }
        prog
    }
}

/// The desktop icon grid as (cell width, cell height) while Windows has
/// "Align icons to grid" on, or None. Two plain queries to the desktop list
/// view, with a short timeout in case Explorer is busy.
pub fn icon_grid() -> Option<(i32, i32)> {
    const LVM_GETITEMSPACING: u32 = 0x1033;
    const LVM_GETEXTENDEDLISTVIEWSTYLE: u32 = 0x1037;
    const LVS_EX_SNAPTOGRID: usize = 0x0008_0000;
    const SMTO_ABORTIFHUNG: u32 = 2;
    unsafe {
        let view = FindWindowExW(host(), 0, w!("SHELLDLL_DefView").as_ptr(), core::ptr::null());
        let lv = if view == 0 { 0 } else { FindWindowExW(view, 0, w!("SysListView32").as_ptr(), core::ptr::null()) };
        if lv == 0 {
            return None;
        }
        let mut r = 0usize;
        if SendMessageTimeoutW(lv, LVM_GETEXTENDEDLISTVIEWSTYLE, 0, 0, SMTO_ABORTIFHUNG, 200, &mut r) == 0 || r & LVS_EX_SNAPTOGRID == 0 {
            return None;
        }
        if SendMessageTimeoutW(lv, LVM_GETITEMSPACING, 0, 0, SMTO_ABORTIFHUNG, 200, &mut r) == 0 {
            return None;
        }
        let (cw, ch) = ((r & 0xFFFF) as i32, ((r >> 16) & 0xFFFF) as i32);
        (cw > 0 && ch > 0).then_some((cw, ch))
    }
}

pub fn is_desktop(h: HWND) -> bool {
    h != 0 && (class_is(h, w!("WorkerW")) || class_is(h, w!("Progman")))
}

/// A visible app window on this virtual desktop.
fn is_app_window(h: HWND) -> bool {
    unsafe {
        if IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
            return false;
        }
        if GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 {
            return false;
        }
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(h, 14 /*DWMWA_CLOAKED*/, &mut cloaked as *mut u32 as _, 4) >= 0 && cloaked != 0 {
            return false;
        }
        let mut r = RECT::default();
        GetWindowRect(h, &mut r);
        r.right > r.left && r.bottom > r.top && !is_desktop(h)
    }
}

/// Is there an app window between `h` and the desktop host? For the desktop
/// itself that means Win+D.
pub fn covers_apps(h: HWND, ours: &dyn Fn(HWND) -> bool) -> bool {
    unsafe {
        let host = host();
        let mut w = GetWindow(h, GW_HWNDNEXT);
        while w != 0 && w != host {
            if !ours(w) && is_app_window(w) {
                return true;
            }
            w = GetWindow(w, GW_HWNDNEXT);
        }
        false
    }
}

/// The window `hwnd` goes after to sit directly above the desktop host, skipping our own windows.
pub fn layer_slot(hwnd: HWND, ours: &dyn Fn(HWND) -> bool) -> HWND {
    unsafe {
        let h = host();
        if h == 0 {
            return HWND_BOTTOM;
        }
        let mut above = GetWindow(h, GW_HWNDPREV);
        while above != 0 && (above == hwnd || ours(above)) {
            above = GetWindow(above, GW_HWNDPREV);
        }
        let topmost = above != 0 && (GetWindowLongPtrW(above, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST) != 0;
        if above == 0 || topmost { HWND_TOP } else { above }
    }
}

/// Places `hwnd` directly above the desktop host.
pub fn sink(hwnd: HWND, ours: &dyn Fn(HWND) -> bool) {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    unsafe { SetWindowPos(hwnd, layer_slot(hwnd, ours), 0, 0, 0, 0, flags) };
}

pub fn set_topmost(hwnd: HWND, on: bool) {
    unsafe {
        SetWindowPos(hwnd, if on { HWND_TOPMOST } else { HWND_NOTOPMOST }, 0, 0, 0, 0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
}

pub fn raise(hwnd: HWND) {
    unsafe {
        SetWindowPos(hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
}
