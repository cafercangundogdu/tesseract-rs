#![cfg_attr(
    not(any(feature = "bundled", feature = "use-system-tesseract")),
    allow(unused_variables, dead_code)
)]
#![allow(clippy::arc_with_non_send_sync)]
#![allow(clippy::type_complexity)]
#![allow(clippy::new_without_default)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]

//! # tesseract-rs
//!
//! `tesseract-rs` provides safe Rust bindings for Tesseract OCR with built-in compilation
//! of Tesseract and Leptonica libraries. This crate aims to make OCR functionality
//! easily accessible in Rust projects while handling the complexity of interfacing
//! with the underlying C++ libraries.
//!
//! ## Usage
//!
//! Here's a basic example of how to use `tesseract-rs`:
//!
//! ```rust
//! use std::error::Error;
//! use std::path::PathBuf;
//! use tesseract_rs::{default_tessdata_dir, TesseractAPI};
//!
//! fn main() -> Result<(), Box<dyn Error>> {
//!     let api = TesseractAPI::new();
//!
//!     // TESSDATA_PREFIX if it is set, otherwise the directory the build
//!     // downloaded the traineddata files into.
//!     let tessdata_dir = std::env::var_os("TESSDATA_PREFIX")
//!         .map(PathBuf::from)
//!         .or_else(default_tessdata_dir)
//!         .ok_or("no tessdata directory")?;
//!     api.init(tessdata_dir.to_str().unwrap(), "eng")?;
//!
//!     let width = 24;
//!     let height = 24;
//!     let bytes_per_pixel = 1;
//!     let bytes_per_line = width * bytes_per_pixel;
//!
//!     // Initialize image data with all white pixels
//!     let mut image_data = vec![255u8; width * height];
//!
//!     // Draw number 9 with clearer distinction
//!     for y in 4..19 {
//!         for x in 7..17 {
//!             // Top bar
//!             if y == 4 && x >= 8 && x <= 15 {
//!                 image_data[y * width + x] = 0;
//!             }
//!             // Top curve left side
//!             if y >= 4 && y <= 10 && x == 7 {
//!                 image_data[y * width + x] = 0;
//!             }
//!             // Top curve right side
//!             if y >= 4 && y <= 11 && x == 16 {
//!                 image_data[y * width + x] = 0;
//!             }
//!             // Middle bar
//!             if y == 11 && x >= 8 && x <= 15 {
//!                 image_data[y * width + x] = 0;
//!             }
//!             // Bottom right vertical line
//!             if y >= 11 && y <= 18 && x == 16 {
//!                 image_data[y * width + x] = 0;
//!             }
//!             // Bottom bar
//!             if y == 18 && x >= 8 && x <= 15 {
//!                 image_data[y * width + x] = 0;
//!             }
//!         }
//!     }
//!
//!     // Set the image data
//!     api.set_image(&image_data, width.try_into().unwrap(), height.try_into().unwrap(), bytes_per_pixel.try_into().unwrap(), bytes_per_line.try_into().unwrap())?;
//!
//!     // Set whitelist for digits only
//!     api.set_variable("tessedit_char_whitelist", "0123456789")?;
//!
//!     // Set PSM mode to single character
//!     api.set_variable("tessedit_pageseg_mode", "10")?;
//!
//!     // Get the recognized text
//!     let text = api.get_utf8_text()?;
//!     println!("Recognized text: {}", text.trim());
//!
//!     Ok(())
//! }
//! ```
pub use error::{Result, TesseractError};
mod error;
mod page_iterator;
mod shim;
pub use page_iterator::PageIterator;
mod result_iterator;
pub use result_iterator::ResultIterator;
mod choice_iterator;
pub use choice_iterator::ChoiceIterator;
mod monitor;
pub use monitor::TessMonitor;
mod result_renderer;
pub use result_renderer::TessResultRenderer;
mod enums;
pub use enums::{
    TessOrientation, TessPageIteratorLevel, TessPageSegMode, TessParagraphJustification,
    TessPolyBlockType, TessTextlineOrder, TessWritingDirection,
};
mod api;
pub use api::TesseractAPI;
mod cache_dir;

/// Name of the tessdata directory inside the build cache. The build script
/// sets it according to `TESSERACT_RS_TESSDATA_VARIANT`. Without a build
/// script run, as on docs.rs, it is the name for the default variant.
const TESSDATA_DIR: &str = match option_env!("TESSERACT_RS_TESSDATA_DIR") {
    Some(name) => name,
    None => "tessdata",
};

/// Directory where the bundled build stores downloaded traineddata files.
///
/// It is the `tessdata` directory inside the build cache: the directory named
/// by `TESSERACT_RS_CACHE_DIR` when that variable is set, otherwise the
/// per-user default (`~/.tesseract-rs` on Linux and FreeBSD,
/// `~/Library/Application Support/tesseract-rs` on macOS and
/// `%APPDATA%\tesseract-rs` on Windows). A crate built with
/// `TESSERACT_RS_TESSDATA_VARIANT` set to `fast` or `standard` returns
/// `tessdata_fast` or `tessdata_standard` in its place.
///
/// The variables are read when the function is called, not when the crate is
/// built.
///
/// Returns `None` when neither is available, for example without `HOME`.
/// The path is not checked. It does not exist on a machine the crate was not
/// built on, and it is not where the files are when the build had to keep its
/// cache in `OUT_DIR`.
///
/// Android has no per-user directory, so there the result is `None` unless
/// `TESSERACT_RS_CACHE_DIR` is set in the environment of the app. An app
/// brings its own traineddata: it passes [`TesseractAPI::init`] the directory
/// it copied the files to, or [`TesseractAPI::init_5`] their contents.
///
/// ```no_run
/// use tesseract_rs::{default_tessdata_dir, TesseractAPI};
///
/// let tessdata_dir = default_tessdata_dir().expect("no default tessdata directory");
/// let api = TesseractAPI::new();
/// api.init(tessdata_dir.to_str().unwrap(), "eng")?;
/// # Ok::<(), tesseract_rs::TesseractError>(())
/// ```
pub fn default_tessdata_dir() -> Option<std::path::PathBuf> {
    let cache_dir =
        cache_dir::env_path(cache_dir::CACHE_DIR_VAR).or_else(cache_dir::user_cache_dir)?;
    Some(cache_dir.join(TESSDATA_DIR))
}

#[cfg(feature = "embed-tessdata")]
mod embedded;
#[cfg(feature = "embed-tessdata")]
pub use embedded::*;

/// Makes the shim throw a C++ exception and catch it the way it does for a
/// call into Tesseract. This exists for the tests of this crate.
///
/// `kind` selects the exception: 1 is a `std::runtime_error`, 2 is an `int`,
/// 3 is `std::bad_alloc` and 4 is a `std::runtime_error` whose message does
/// not fit the buffer. Any other value throws nothing.
#[cfg(any(feature = "bundled", feature = "use-system-tesseract"))]
#[doc(hidden)]
pub fn throw_in_shim(kind: i32) -> Result<()> {
    shim::tess_api! {
        fn test_throw(kind: std::os::raw::c_int);
    }
    unsafe { test_throw(kind) }
}
