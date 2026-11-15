//! "Start with Windows" as a logon task. Explorer runs the Run key apps one by
//! one, so Crow could take minutes. The task starts right away. No admin needed.

use crate::ffi::*;
use crate::util::*;
use core::ffi::c_void;
use core::ptr::null_mut;

pub const NAME: &[u16] = w!("Crow DO");

const CLSID_TASK_SCHEDULER: GUID = guid(0x0F87369F, 0xA4E5, 0x4CFC, [0xBD, 0x3E, 0x73, 0xE6, 0x15, 0x45, 0x72, 0xDD]);
const IID_TASK_SERVICE: GUID = guid(0x2FABA4C7, 0x4DA9, 0x4013, [0x96, 0x97, 0x20, 0xCC, 0x3F, 0xD4, 0x0F, 0x85]);

/// Empty VARIANT for the optional arguments.
#[repr(C)]
#[derive(Clone, Copy)]
struct Variant {
    vt: u16,
    r: [u16; 3],
    v: [usize; 2],
}
const EMPTY: Variant = Variant { vt: 0, r: [0; 3], v: [0; 2] };

/// Hand-made BSTR (length, text, NUL). Fine for [in] arguments.
struct Bstr(WString);
impl Bstr {
    fn new(s: &[u16]) -> Bstr {
        let s = trim_nul(s);
        let n = (s.len() * 2) as u32;
        let mut b = WString::with_capacity(s.len() + 3);
        b.push(n as u16);
        b.push((n >> 16) as u16);
        b.extend_from_slice(s);
        b.push(0);
        Bstr(b)
    }
    fn ptr(&self) -> *const u16 {
        unsafe { self.0.as_ptr().add(2) }
    }
}

struct Com(*mut c_void);
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { com_release(self.0) }
    }
}

/// The Task Scheduler root folder.
unsafe fn root_folder() -> Option<Com> {
    let mut svc = null_mut();
    if CoCreateInstance(&CLSID_TASK_SCHEDULER, null_mut(), CLSCTX_INPROC_SERVER, &IID_TASK_SERVICE, &mut svc) < 0 || svc.is_null() {
        return None;
    }
    let svc = Com(svc);
    let connect: unsafe extern "system" fn(*mut c_void, Variant, Variant, Variant, Variant) -> HRESULT = core::mem::transmute(vt(svc.0, 10));
    if connect(svc.0, EMPTY, EMPTY, EMPTY, EMPTY) < 0 {
        return None;
    }
    let get_folder: unsafe extern "system" fn(*mut c_void, *const u16, *mut *mut c_void) -> HRESULT = core::mem::transmute(vt(svc.0, 7));
    let path = Bstr::new(w!("\\"));
    let mut f = null_mut();
    if get_folder(svc.0, path.ptr(), &mut f) < 0 || f.is_null() {
        return None;
    }
    Some(Com(f))
}

/// Current user's SID.
fn user_sid() -> Option<WString> {
    unsafe {
        let mut tok: HANDLE = 0;
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) == 0 {
            return None;
        }
        let mut buf = [0usize; 64];
        let mut len = 0u32;
        let ok = GetTokenInformation(tok, 1 /*TokenUser*/, buf.as_mut_ptr() as *mut c_void, (buf.len() * 8) as u32, &mut len) != 0;
        CloseHandle(tok);
        if !ok {
            return None;
        }
        let mut s: PWSTR = null_mut();
        if ConvertSidToStringSidW(buf[0] as *mut c_void, &mut s) == 0 || s.is_null() {
            return None;
        }
        let out = core::slice::from_raw_parts(s, crate::rt::wcslen(s)).to_vec();
        LocalFree(s as isize);
        Some(out)
    }
}

fn xml_escape(s: &[u16]) -> WString {
    let mut o = WString::with_capacity(s.len());
    for &c in trim_nul(s) {
        match c {
            0x26 => o.extend_from_slice(trim_nul(w!("&amp;"))),
            0x3C => o.extend_from_slice(trim_nul(w!("&lt;"))),
            0x3E => o.extend_from_slice(trim_nul(w!("&gt;"))),
            0x22 => o.extend_from_slice(trim_nul(w!("&quot;"))),
            _ => o.push(c),
        }
    }
    o
}

/// Creates or updates the task that runs `exe --background`.
pub fn register(exe: &[u16]) -> bool {
    let Some(sid) = user_sid() else { return false };
    let xml = wcat(&[
        w!("<?xml version=\"1.0\" encoding=\"UTF-16\"?><Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">"),
        w!("<RegistrationInfo><Description>Starts Crow DO when you sign in.</Description></RegistrationInfo>"),
        w!("<Triggers><LogonTrigger><Enabled>true</Enabled><UserId>"), &sid, w!("</UserId></LogonTrigger></Triggers>"),
        w!("<Principals><Principal id=\"Author\"><UserId>"), &sid,
        w!("</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>"),
        w!("<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>"),
        w!("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>"),
        w!("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>4</Priority>"),
        w!("<IdleSettings><StopOnIdleEnd>false</StopOnIdleEnd></IdleSettings></Settings>"),
        w!("<Actions Context=\"Author\"><Exec><Command>&quot;"), &xml_escape(exe),
        w!("&quot;</Command><Arguments>--background</Arguments></Exec></Actions></Task>"),
    ]);
    unsafe {
        let Some(f) = root_folder() else { return false };
        type Reg = unsafe extern "system" fn(*mut c_void, *const u16, *const u16, i32, Variant, Variant, i32, Variant, *mut *mut c_void) -> HRESULT;
        let reg: Reg = core::mem::transmute(vt(f.0, 16));
        let (name, xml) = (Bstr::new(NAME), Bstr::new(&xml));
        let mut t = null_mut();
        // TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN
        let ok = reg(f.0, name.ptr(), xml.ptr(), 6, EMPTY, EMPTY, 3, EMPTY, &mut t) >= 0;
        com_release(t);
        ok
    }
}

pub fn remove() {
    unsafe {
        let Some(f) = root_folder() else { return };
        let del: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> HRESULT = core::mem::transmute(vt(f.0, 15));
        let name = Bstr::new(NAME);
        del(f.0, name.ptr(), 0);
    }
}

pub fn exists() -> bool {
    unsafe {
        let Some(f) = root_folder() else { return false };
        let get: unsafe extern "system" fn(*mut c_void, *const u16, *mut *mut c_void) -> HRESULT = core::mem::transmute(vt(f.0, 13));
        let name = Bstr::new(NAME);
        let mut t = null_mut();
        let ok = get(f.0, name.ptr(), &mut t) >= 0 && !t.is_null();
        com_release(t);
        ok
    }
}
