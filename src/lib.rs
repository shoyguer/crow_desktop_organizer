//! Crow is an ultra light desktop folder organizer for Windows. It uses no std,
//! no CRT and no UI framework, only raw Win32 and a hand written rasterizer.
//! This library holds everything shared by the app and its installer.
#![no_std]
#![allow(clippy::missing_safety_doc, clippy::too_many_arguments)]

extern crate alloc;

#[macro_use]
pub mod util;
pub mod actions;
pub mod app;
pub mod art;
pub mod backup;
pub mod blur;
pub mod config;
pub mod desk;
pub mod drop;
pub mod edit;
pub mod ffi;
pub mod folder;
pub mod gfx;
pub mod glyph;
pub mod i18n;
pub mod image;
pub mod input;
pub mod installer;
pub mod items;
pub mod net;
pub mod popup;
pub mod prefs;
pub mod preview;
pub mod raster;
pub mod rt;
pub mod settings;
pub mod search;
pub mod snapshot;
pub mod sorting;
pub mod store;
pub mod svg;
pub mod task;
pub mod text;
pub mod ui;
pub mod uikit;
pub mod undo;
pub mod update;

pub use app::Fonts;
