//! Trigon: SolidCraft's parametric CAD on iPadOS and macOS.
//!
//! The application itself (sketches, constraint solver, timeline, B-rep kernel, UI) is SolidCraft,
//! pinned in the workspace manifest. This crate hosts it two ways:
//!
//! - [`host`] + [`ffi`]: the native host. The iPad app's UIKit view owns the `CAMetalLayer`, reads
//!   Apple Pencil and touches itself and calls the C API; SolidCraft draws into the layer.
//! - `desktop` (feature `desktop`): an eframe window, for macOS today.

pub mod analysis;
pub mod animate;
pub mod batch;
pub mod crash_log;
pub mod document;
pub mod ffi;
pub mod host;
pub mod keypad;
pub mod looks_panel;
pub mod pickers;
pub mod prefs_file;
pub mod setup;
pub mod workspaces;

#[cfg(feature = "desktop")]
pub mod cli;
#[cfg(feature = "desktop")]
pub mod desktop;
