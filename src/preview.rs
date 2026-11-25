//! Small pictures for the tooltips of the look options. They show a folder
//! drawn with the current settings, or with the value under the pointer or
//! being dragged, so each change can be seen before it's made. A picture is
//! only drawn when its tooltip shows, and the popup keeps it until something
//! it shows changes.

use crate::app::App;
use crate::ffi::{FW_NORMAL, FW_SEMIBOLD};
use crate::gfx::*;
use crate::i18n::tr;
use crate::store;
use crate::text;
use crate::util::*;
use alloc::vec::Vec;

/// A folder with the current background, corners, header, text, icons and shadow.
pub const CARD: u8 = 1;

/// Values a picture can show instead of the current setting.
pub const NONE: u8 = 0;
pub const BG: u8 = 1;
pub const FONT: u8 = 2;
pub const ICON: u8 = 3;
pub const HEADER: u8 = 4;
pub const COLOR: u8 = 5;

/// What one picture shows.
pub struct Look {
    pub g: crate::config::Global,
    pub color: u32,
    pub header: u8,
}

impl Look {
    /// The current settings with `over` applied. `color` and `header` are the folder's own.
    pub fn new(app: &App, color: u32, header: u8, over: (u8, i64)) -> Look {
        let mut l = Look { g: app.g.clone(), color, header };
        let v = over.1;
        match over.0 {
            BG => l.g.bg = (l.g.bg & 0xFF00_0000) | (v as u32 & 0x00FF_FFFF),
            FONT => {
                l.g.font_size = v as i32;
                l.g.title_size = v as i32 + 1;
            }
            ICON => l.g.icon_size = v as i32,
            HEADER => l.header = v as u8,
            COLOR => l.color = v as u32 | 0xFF00_0000,
            _ => {}
        }
        l
    }

    /// Identifies the picture, to know when it has to be drawn again.
    pub fn key(&self, sc: f32) -> u64 {
        let g = &self.g;
        let v = [self.color as i64, self.header as i64, g.bg as i64, g.border as i64, g.radius as i64, g.header_strength as i64,
            g.font_size as i64, g.title_size as i64, g.icon_size as i64, g.shadow as i64, (sc * 100.0) as i64];
        v.iter().fold(0u64, |h, x| fnv(h, &x.to_le_bytes()))
    }
}

/// A shortcut to show in the picture: its icon and name.
struct Item {
    px: Vec<u32>,
    s: i32,
    name: WString,
}

/// Up to three real shortcuts, from folder `prefer` or else the first one that has some.
fn items(app: &mut App, prefer: Option<usize>) -> Vec<Item> {
    let App { wins, g, fonts, .. } = app;
    let k = prefer.filter(|&k| wins.get(k).is_some_and(|w| !w.items.is_empty())).or_else(|| wins.iter().position(|w| w.items.len() >= 2));
    let Some(f) = k.and_then(|k| wins.get_mut(k)) else { return Vec::new() };
    f.prewarm(g, fonts);
    (0..f.items.len().min(3))
        .filter_map(|j| f.icon_copy(g, j).map(|(px, s)| Item { px, s, name: store::label(&f.dir, &f.items[j]).to_vec() }))
        .collect()
}

/// A colorful backdrop, so the background opacity and the shadow can be seen.
fn wallpaper(cv: &mut Canvas, w: f32, h: f32, sc: f32) {
    cv.rrect(0.0, 0.0, w, h, 6.0 * sc, 0xFF3F5A8C, 0xFF7A4E86, 255, 1.0);
    cv.rrect(w * 0.55, -h * 0.3, w * 0.7, h * 0.9, h * 0.45, 0x5AFFB55E, 0x00FFB55E, 255, 30.0 * sc);
}

/// Draws the header in the look's style, clipped to the card, like folder.rs does.
fn header(cv: &mut Canvas, l: &Look, (x, y, w, h): (f32, f32, f32, f32), r: f32, hdr: f32, sc: f32) -> u32 {
    let k = l.g.header_strength as f32 / 100.0;
    let acc = l.color & 0x00FF_FFFF;
    let old = cv.clip;
    let mut title = l.g.title;
    cv.set_clip(x as i32, y as i32, (x + w) as i32, (y + h) as i32);
    match l.header {
        0 => {
            let a = (k * 255.0).min(255.0) as u32;
            cv.rrect(x, y, w, hdr, r, acc | a << 24, acc, 255, 1.0);
        }
        1 => {
            let a = (k * 2.8 * 255.0).clamp(40.0, 235.0) as u32;
            cv.set_clip(x as i32, y as i32, (x + w) as i32, (y + hdr) as i32);
            cv.rrect(x, y, w, hdr + r + 2.0, r, acc | a << 24, acc | (a * 4 / 5) << 24, 255, 1.0);
            let c = mix(l.g.bg | 0xFF00_0000, l.color | 0xFF00_0000, a as f32 / 255.0);
            if ((c >> 16 & 255) * 77 + (c >> 8 & 255) * 150 + (c & 255) * 29) >> 8 > 150 {
                title = 0xFF16171A;
            }
        }
        2 => {
            let lc = 0x00FF_FFFF | ((l.g.border >> 24) / 2) << 24;
            cv.rrect(x + 8.0 * sc, y + hdr - 1.0 * sc, w - 16.0 * sc, 1.0 * sc, 0.0, lc, lc, 255, 1.0);
        }
        _ => {}
    }
    cv.clip = old;
    title
}

/// The open folder card in `l`'s look. With `measure` it only returns its size.
fn card(cv: &mut Canvas, app: &mut App, l: &Look, x: f32, y: f32, sc: f32, items: &[Item], measure: bool) -> (f32, f32) {
    let g = &l.g;
    let isz = (g.icon_size as f32 * sc) as i32;
    let cw = (isz as f32 + 22.0 * sc).max(72.0 * sc);
    let n = items.len().max(3);
    let pad = 10.0 * sc;
    let w = cw * n as f32 + pad * 2.0;
    let lf = app.fonts.get(&g.font, (g.font_size as f32 * sc) as i32, FW_NORMAL);
    let lh = text::render(&to_w("Ag"), lf, 200, 1, false).h as f32;
    let hdr = (g.title_size as f32 + 22.0) * sc;
    let h = hdr + 8.0 * sc + 7.0 * sc + isz as f32 + 4.0 * sc + lh + 10.0 * sc;
    if measure {
        return (w, h);
    }
    let r = g.radius as f32 * sc;
    if g.shadow {
        // the quick shadow leaves its middle out, which only works under an opaque card
        if g.bg >> 24 == 255 {
            cv.shadow(x, y + 6.0 * sc, w, h, r, 0x70000000, 255, 16.0 * sc);
        } else {
            cv.rrect(x, y + 6.0 * sc, w, h, r, 0x70000000, 0x70000000, 255, 16.0 * sc);
        }
    }
    cv.rrect(x, y, w, h, r, g.bg, g.bg, 255, 1.0);
    cv.rrect_stroke(x, y, w, h, r, 1.0 * sc, g.border, g.border, 255);
    let tc = header(cv, l, (x, y, w, h), r, hdr, sc);
    // folder glyph and title, like the real header
    let gs = (hdr * 0.62) as i32;
    let gl = crate::glyph::folder(gs, l.color, 1.0);
    cv.blit(&gl, gs, gs, x + pad, y + (hdr - gs as f32) / 2.0, gs as f32, gs as f32, 256);
    let tf = app.fonts.get(&g.font, (g.title_size as f32 * sc) as i32, FW_SEMIBOLD);
    let t = text::render(&to_w(tr("default.programs")), tf, (w - pad * 3.0 - gs as f32) as i32, 1, false);
    cv.mask(&t.a, t.w, t.h, (x + pad + gs as f32 + 8.0 * sc) as i32, (y + (hdr - t.h as f32) / 2.0) as i32, pm(tc, 255));
    // shortcuts, with their real icons when there are some
    let cy = y + hdr + 8.0 * sc;
    for k in 0..n {
        let cx = x + pad + cw * k as f32;
        let ix = cx + (cw - isz as f32) / 2.0;
        match items.get(k) {
            Some(it) => {
                cv.blit(&it.px, it.s, it.s, round(ix), round(cy + 7.0 * sc), isz as f32, isz as f32, 256);
                let m = text::render(&it.name, lf, (cw - 6.0 * sc) as i32, 1, true);
                cv.mask(&m.a, m.w, m.h, (cx + (cw - m.w as f32) / 2.0) as i32, (cy + 7.0 * sc + isz as f32 + 4.0 * sc) as i32, pm(g.text, 255));
            }
            None => {
                let c = mix(l.color | 0xFF00_0000, 0xFFFFFFFF, 0.25 * k as f32);
                cv.rrect(ix, cy + 7.0 * sc, isz as f32, isz as f32, isz as f32 * 0.24, c, c, 255, 1.0);
                cv.rrect(cx + cw * 0.25, cy + 11.0 * sc + isz as f32, cw * 0.5, lh * 0.55, lh * 0.27, 0x50FFFFFF, 0x50FFFFFF, 255, 1.0);
            }
        }
    }
    (w, h)
}

/// Draws the picture for look `l`, as (pixels, width, height). The shortcuts
/// come from folder `prefer` when it has some.
pub fn render(app: &mut App, l: &Look, sc: f32, prefer: Option<usize>) -> (Vec<u32>, i32, i32) {
    let s = sc * 0.8;
    let its = items(app, prefer);
    let mut tmp = Canvas::mem(1, 1);
    let (cw, ch) = card(&mut tmp, app, l, 0.0, 0.0, s, &its, true);
    let m = 18.0 * s;
    let (w, h) = ((cw + m * 2.0) as i32, (ch + m * 2.0) as i32);
    let mut cv = Canvas::mem(w, h);
    wallpaper(&mut cv, w as f32, h as f32, sc);
    card(&mut cv, app, l, m, m, s, &its, false);
    (cv.into_vec(), w, h)
}
