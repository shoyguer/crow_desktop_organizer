//! Backups of the whole layout: crow.ini plus the shortcuts of every folder,
//! in one `.crowdo` file. Restoring one first saves the current setup next to
//! it, so nothing is ever lost.
//!
//! The file is "CROWDOBK", then entries of: kind (1 file, 2 folder, 0 end),
//! u16 path length and the UTF-16 path, and for files a u64 size and the bytes.

use crate::app::App;
use crate::ffi::*;
use crate::i18n::tr;
use crate::store;
use crate::util::*;
use alloc::vec::Vec;

const MAGIC: &[u8; 8] = b"CROWDOBK";
const CHUNK: usize = 64 << 10;

struct Out(HANDLE);
impl Out {
    fn put(&self, b: &[u8]) -> bool {
        let mut n = 0u32;
        unsafe { WriteFile(self.0, b.as_ptr() as _, b.len() as u32, &mut n, core::ptr::null_mut()) != 0 && n as usize == b.len() }
    }
    fn head(&self, kind: u8, rel: &[u16]) -> bool {
        let rel = trim_nul(rel);
        let mut b = Vec::with_capacity(3 + rel.len() * 2);
        b.push(kind);
        b.extend_from_slice(&(rel.len() as u16).to_le_bytes());
        for c in rel {
            b.extend_from_slice(&c.to_le_bytes());
        }
        self.put(&b)
    }
    /// Adds a file, copied in pieces so big ones don't need much memory.
    fn file(&self, rel: &[u16], path: &[u16]) -> bool {
        let Some(size) = file_size(path) else { return true };
        unsafe {
            let h = CreateFileW(wz(path).as_ptr(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, core::ptr::null(), OPEN_EXISTING, 0, 0);
            if h == INVALID_HANDLE_VALUE {
                return true;
            }
            let mut ok = self.head(1, rel) && self.put(&size.to_le_bytes());
            let mut buf = alloc::vec![0u8; CHUNK];
            let mut left = size;
            while ok && left > 0 {
                let want = (left as usize).min(CHUNK);
                let mut got = 0u32;
                if ReadFile(h, buf.as_mut_ptr() as _, want as u32, &mut got, core::ptr::null_mut()) == 0 || got == 0 {
                    // the file got shorter, pad it so the backup stays readable
                    buf[..want].fill(0);
                    got = want as u32;
                }
                ok = self.put(&buf[..got as usize]);
                left -= got as u64;
            }
            CloseHandle(h);
            ok
        }
    }
    /// Adds a folder and everything in it.
    fn dir(&self, rel: &[u16], path: &[u16], depth: u32) -> bool {
        if depth > 16 || !self.head(2, rel) {
            return depth > 16;
        }
        for name in list_files(path) {
            let (r, p) = (wcat(&[rel, w!("\\"), &name]), wcat(&[path, w!("\\"), &name]));
            let ok = if is_dir(&p) { self.dir(&r, &p, depth + 1) } else { self.file(&r, &p) };
            if !ok {
                return false;
            }
        }
        true
    }
}

/// Writes a backup of the current layout to `path`.
fn write(app: &App, path: &[u16]) -> bool {
    let dirs: Vec<WString> = app.wins.iter().map(|w| w.dir.clone()).collect();
    write_dirs(&dirs, path)
}

fn write_dirs(dirs: &[WString], path: &[u16]) -> bool {
    let h = unsafe { CreateFileW(wz(path).as_ptr(), GENERIC_WRITE, 0, core::ptr::null(), CREATE_ALWAYS, 0, 0) };
    if h == INVALID_HANDLE_VALUE {
        return false;
    }
    let o = Out(h);
    let mut ok = o.put(MAGIC) && o.file(w!("crow.ini"), &store::ini_path());
    for d in dirs {
        ok = ok && o.dir(file_name(d), d, 0);
    }
    ok = ok && o.put(&[0]);
    unsafe { CloseHandle(h) };
    if !ok {
        unsafe { DeleteFileW(wz(path).as_ptr()) };
    }
    ok
}

struct In {
    h: HANDLE,
}
impl In {
    fn get(&self, b: &mut [u8]) -> bool {
        let mut n = 0u32;
        unsafe { ReadFile(self.h, b.as_mut_ptr() as _, b.len() as u32, &mut n, core::ptr::null_mut()) != 0 && n as usize == b.len() }
    }
    fn u16(&self) -> Option<u16> {
        let mut b = [0u8; 2];
        self.get(&mut b).then(|| u16::from_le_bytes(b))
    }
    fn u64(&self) -> Option<u64> {
        let mut b = [0u8; 8];
        self.get(&mut b).then(|| u64::from_le_bytes(b))
    }
    /// Next entry as (kind, path). Kind 0 is the end.
    fn head(&self) -> Option<(u8, WString)> {
        let mut k = [0u8; 1];
        if !self.get(&mut k) {
            return None;
        }
        if k[0] == 0 {
            return Some((0, Vec::new()));
        }
        let n = self.u16()? as usize;
        let mut b = alloc::vec![0u8; n * 2];
        if !self.get(&mut b) {
            return None;
        }
        Some((k[0], b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()))
    }
    /// Copies (or with `out` 0, skips) `size` bytes.
    fn copy(&self, size: u64, out: HANDLE) -> bool {
        let mut buf = alloc::vec![0u8; CHUNK];
        let mut left = size;
        while left > 0 {
            let want = (left as usize).min(CHUNK);
            if !self.get(&mut buf[..want]) {
                return false;
            }
            if out != 0 {
                let mut n = 0u32;
                if unsafe { WriteFile(out, buf.as_ptr() as _, want as u32, &mut n, core::ptr::null_mut()) } == 0 {
                    return false;
                }
            }
            left -= want as u64;
        }
        true
    }
}

/// Only crow.ini and paths inside the f<number> folders are accepted, so a
/// backup can never write anywhere else.
fn safe(kind: u8, rel: &[u16]) -> bool {
    let parts: Vec<&[u16]> = rel.split(|&c| c == b'\\' as u16).collect();
    let bad = |p: &&[u16]| {
        p.is_empty() || *p == [46u16] || *p == [46u16, 46] || p.iter().any(|&c| c < 32 || b"/:*?\"<>|".iter().any(|&b| b as u16 == c))
    };
    if parts.len() > 18 || parts.iter().any(bad) {
        return false;
    }
    let first = parts[0];
    if parts.len() == 1 && kind == 1 {
        return weq_ic(first, w!("crow.ini"));
    }
    first.len() >= 2 && first.len() <= 10 && (first[0] == b'f' as u16) && first[1..].iter().all(|&c| (b'0' as u16..=b'9' as u16).contains(&c))
}

/// Reads a backup through once to check it. With `to`, it also writes the files under that folder.
fn read(path: &[u16], to: Option<&[u16]>) -> bool {
    let h = unsafe { CreateFileW(wz(path).as_ptr(), GENERIC_READ, FILE_SHARE_READ, core::ptr::null(), OPEN_EXISTING, 0, 0) };
    if h == INVALID_HANDLE_VALUE {
        return false;
    }
    let r = In { h };
    let mut magic = [0u8; 8];
    let mut ok = r.get(&mut magic) && &magic == MAGIC;
    let mut has_ini = false;
    while ok {
        let Some((kind, rel)) = r.head() else {
            ok = false;
            break;
        };
        if kind == 0 {
            break;
        }
        if !safe(kind, &rel) {
            ok = false;
            break;
        }
        let dst = to.map(|d| wcat(&[d, w!("\\"), &rel]));
        match kind {
            2 => {
                if let Some(d) = &dst {
                    mkdir(d);
                }
            }
            1 => {
                has_ini |= weq_ic(&rel, w!("crow.ini"));
                let Some(size) = r.u64() else {
                    ok = false;
                    break;
                };
                let out = match &dst {
                    Some(d) => unsafe { CreateFileW(wz(d).as_ptr(), GENERIC_WRITE, 0, core::ptr::null(), CREATE_ALWAYS, 0, 0) },
                    None => 0,
                };
                if out == INVALID_HANDLE_VALUE {
                    ok = false;
                    break;
                }
                ok = r.copy(size, out);
                if out != 0 {
                    unsafe { CloseHandle(out) };
                }
            }
            _ => ok = false,
        }
    }
    unsafe { CloseHandle(h) };
    ok && has_ini
}

/// A save or open dialog for backup files. Returns the chosen path.
fn dialog(owner: HWND, save: bool) -> Option<WString> {
    let mut buf = [0u16; 1024];
    if save {
        let name = to_w(tr("backup.file_name"));
        buf[..name.len().min(200)].copy_from_slice(&name[..name.len().min(200)]);
    }
    let mut f = alloc::string::String::from(tr("backup.file_type"));
    f.push_str(" (*.crowdo)\0*.crowdo\0");
    let filter = wz(&to_w(&f));
    let docs = wz(parent_dir(&store::root()));
    unsafe {
        let mut of: OPENFILENAMEW = core::mem::zeroed();
        of.lStructSize = core::mem::size_of::<OPENFILENAMEW>() as u32;
        of.hwndOwner = owner;
        of.lpstrFilter = filter.as_ptr();
        of.lpstrFile = buf.as_mut_ptr();
        of.nMaxFile = buf.len() as u32;
        of.lpstrInitialDir = docs.as_ptr();
        of.lpstrDefExt = w!("crowdo").as_ptr();
        of.Flags = OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER | if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST };
        let ok = if save { GetSaveFileNameW(&mut of) } else { GetOpenFileNameW(&mut of) };
        (ok != 0).then(|| trim_nul(&buf).to_vec())
    }
}

impl App {
    /// Saves the layout and all shortcuts to a file the user picks.
    pub fn export_backup(&mut self, owner: HWND) {
        self.save();
        let Some(path) = dialog(owner, true) else { return };
        let ok = write(self, &path);
        self.toast(alloc::string::String::from(tr(if ok { "backup.saved" } else { "backup.failed" })), false);
    }

    /// Replaces the layout and shortcuts with a backup. The current ones are
    /// saved next to Crow DO's folder first, and the old shortcuts go to the Recycle Bin.
    pub fn import_backup(&mut self, owner: HWND) {
        let Some(path) = dialog(owner, false) else { return };
        if !read(&path, None) {
            self.toast(alloc::string::String::from(tr("backup.not_valid")), false);
            return;
        }
        self.save();
        let root = store::root();
        let keep = store::unique_path(parent_dir(&root), &to_w(tr("backup.before_name")));
        if !write(self, &keep) {
            self.toast(alloc::string::String::from(tr("backup.failed")), false);
            return;
        }
        self.close_popup(false);
        self.forget_undo();
        let dirs: Vec<WString> = self.wins.iter().map(|w| w.dir.clone()).collect();
        while !self.wins.is_empty() {
            self.remove_folder(self.wins.len() - 1);
        }
        for d in &dirs {
            store::recycle(d);
            unsafe { DeleteFileW(wz(&store::IconCache::path(d)).as_ptr()) };
        }
        let ok = read(&path, Some(&root));
        // load what was restored, as if crow.ini had just been edited
        self.last_ini.clear();
        self.reload();
        self.hotkey_ok = self.set_hotkey();
        self.desk_known = None;
        self.desk_snapshot();
        self.toast(alloc::string::String::from(tr(if ok { "backup.restored" } else { "backup.failed" })), false);
    }
}
