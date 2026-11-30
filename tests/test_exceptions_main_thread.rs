//! Exceptions on the main thread of the process.
//!
//! The test harness runs every test on a thread of its own, so
//! test_exceptions.rs never touches the main thread. This file is built
//! without the harness (see Cargo.toml) and `main` is the test. It is also
//! the only test in its process, which the check that changes the
//! environment relies on.

mod common;

use common::create_api_with_image;
use tesseract_rs::{throw_in_shim, TesseractError};

fn thrown(kind: i32) -> String {
    match throw_in_shim(kind) {
        Err(TesseractError::Exception(description)) => description,
        other => panic!("kind {}: expected an exception, got {:?}", kind, other),
    }
}

/// Tesseract looks at TESSDATA_PREFIX during init, with a std::filesystem
/// call that throws when the path cannot be examined. A name that is too
/// long is one such path, a directory without search permission another.
/// Tesseract 5.5.2 and 5.5.5 both throw.
#[cfg(unix)]
fn init_with_unusable_tessdata_prefix() {
    let saved = std::env::var_os("TESSDATA_PREFIX");
    let tessdata_dir = common::get_tessdata_dir();
    std::env::set_var("TESSDATA_PREFIX", "x".repeat(5000));

    let api = tesseract_rs::TesseractAPI::new();
    let result = api.init(&tessdata_dir, "eng");

    match saved {
        Some(value) => std::env::set_var("TESSDATA_PREFIX", value),
        None => std::env::remove_var("TESSDATA_PREFIX"),
    }

    match result {
        Err(TesseractError::Exception(description)) => {
            assert!(description.contains("filesystem"), "{}", description);
        }
        // A Tesseract that ignores the variable instead.
        Ok(()) => {}
        Err(other) => panic!("unexpected error: {:?}", other),
    }

    api.init(&tessdata_dir, "eng")
        .expect("init after the exception failed");
}

fn main() {
    let description = thrown(1);
    assert!(description.contains("runtime_error"), "{}", description);
    assert!(
        description.ends_with(": thrown on purpose"),
        "{}",
        description
    );
    assert_eq!(thrown(2), "unknown exception");
    assert!(thrown(3).contains("bad_alloc"));
    assert!(throw_in_shim(0).is_ok());

    // A call that throws inside Tesseract 5.5.2 and fails without an
    // exception in later versions. The engine has to survive it either way.
    let api = create_api_with_image();
    let _ = api.detect_os();
    let text = api.get_utf8_text().expect("get_utf8_text failed");
    assert!(!text.trim().is_empty(), "no text recognized");
    drop(api);

    #[cfg(unix)]
    init_with_unusable_tessdata_prefix();

    println!("test_exceptions_main_thread: ok");
}
