//! A C++ exception thrown inside Tesseract comes back as an error.
//!
//! The first group makes the shim throw on purpose, so it does not depend on
//! what a particular Tesseract version does. The second group runs calls
//! that throw in Tesseract 5.5.2. One of them still throws in 5.5.5.

mod common;

use common::{create_api_with_image, get_tessdata_dir, load_test_image};
use std::thread;
use tesseract_rs::{throw_in_shim, TesseractAPI, TesseractError};

/// The description of the exception that `throw_in_shim(kind)` reports.
fn thrown(kind: i32) -> String {
    match throw_in_shim(kind) {
        Err(TesseractError::Exception(description)) => description,
        other => panic!("kind {}: expected an exception, got {:?}", kind, other),
    }
}

/// Checks the three kinds of exception on the calling thread.
fn check_all_kinds() {
    // The type name is spelled differently by each compiler, the message is
    // the one given to the constructor.
    let description = thrown(1);
    assert!(description.contains("runtime_error"), "{}", description);
    assert!(
        description.ends_with(": thrown on purpose"),
        "{}",
        description
    );

    assert_eq!(thrown(2), "unknown exception");

    let description = thrown(3);
    assert!(description.contains("bad_alloc"), "{}", description);

    assert!(throw_in_shim(0).is_ok());
}

/// Runs OCR on the sample image and checks that text comes out.
fn recognize_sample(api: &TesseractAPI) {
    let (image_data, width, height) =
        load_test_image("sample_text.png").expect("Failed to load test image");
    api.set_image(
        &image_data,
        width as i32,
        height as i32,
        3,
        3 * width as i32,
    )
    .expect("set_image failed");
    let text = api.get_utf8_text().expect("get_utf8_text failed");
    assert!(!text.trim().is_empty(), "no text recognized");
}

// ---------------------------------------------------------------------------
// Exceptions thrown on purpose
// ---------------------------------------------------------------------------

// The test harness runs each test on a thread of its own, so this is already
// not the main thread. test_exceptions_main_thread.rs covers that one.
#[test]
fn test_exceptions_come_back_as_errors() {
    check_all_kinds();
}

#[test]
fn test_exceptions_on_spawned_threads() {
    let threads: Vec<_> = (0..8)
        .map(|_| {
            thread::spawn(|| {
                for _ in 0..200 {
                    check_all_kinds();
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().expect("a thread failed");
    }
}

#[test]
fn test_exception_error_message() {
    let error = throw_in_shim(1).unwrap_err();
    let text = error.to_string();
    assert!(
        text.starts_with("Tesseract threw an exception: "),
        "{}",
        text
    );
    assert!(text.ends_with("thrown on purpose"), "{}", text);
}

#[test]
fn test_long_exception_message_is_cut() {
    // The buffer for the description holds 512 bytes including the NUL.
    let description = thrown(4);
    assert_eq!(description.len(), 511);
    assert!(description.ends_with("xxxx"), "{}", description);
}

#[test]
fn test_api_works_between_exceptions() {
    let api = create_api_with_image();
    for kind in 1..=4 {
        assert!(throw_in_shim(kind).is_err());
        recognize_sample(&api);
        assert!(api.mean_text_conf().expect("mean_text_conf failed") > 0);
    }
    drop(api);
    assert!(throw_in_shim(0).is_ok());
}

// ---------------------------------------------------------------------------
// Exceptions thrown by Tesseract
//
// With Tesseract 5.5.2 each of these calls ended the process before the
// shim existed. A later Tesseract may handle the situation without throwing,
// so the tests accept a plain failure as well. What they insist on is that
// the call returns and that the engine can be used afterwards.
// ---------------------------------------------------------------------------

/// Orientation and script detection needs a model for the legacy engine.
/// With the LSTM-only models of tessdata_best, Tesseract 5.5.2 ends up in
/// `done.at(-1)` and throws std::out_of_range. Tesseract 5.5.5 returns false.
#[test]
fn test_detect_os_without_legacy_model() {
    let api = create_api_with_image();
    match api.detect_os() {
        Err(TesseractError::Exception(description)) => {
            assert!(description.contains("out_of_range"), "{}", description);
        }
        Err(TesseractError::OcrError) => {}
        // TESSDATA_PREFIX may point to a model that has a legacy engine.
        Ok(_) => {}
        Err(other) => panic!("unexpected error: {:?}", other),
    }
    recognize_sample(&api);
}

/// Listing the languages walks the data directory with std::filesystem,
/// which throws when the directory does not exist. A failed init() leaves
/// the engine with such a directory. Tesseract 5.5.2 and 5.5.5 both throw.
#[test]
fn test_available_languages_of_missing_directory() {
    let missing = std::env::temp_dir().join(format!(
        "tesseract-rs-missing-tessdata-{}",
        std::process::id()
    ));
    let api = TesseractAPI::new();
    assert!(api.init(&missing, "eng").is_err());

    match api.get_available_languages() {
        Err(TesseractError::Exception(description)) => {
            assert!(description.contains("filesystem"), "{}", description);
        }
        Ok(languages) => assert!(languages.is_empty(), "{:?}", languages),
        Err(other) => panic!("unexpected error: {:?}", other),
    }

    api.init(get_tessdata_dir(), "eng")
        .expect("init after the exception failed");
    recognize_sample(&api);
}

/// A traineddata file starts with a table of offsets. An offset behind the
/// end of the data gives an entry a negative size, and Tesseract 5.5.2
/// resizes a vector to it, which throws std::length_error. Tesseract 5.5.5
/// rejects the data.
#[test]
fn test_init_5_with_broken_traineddata() {
    let mut data = Vec::new();
    data.extend_from_slice(&1u32.to_le_bytes());
    data.extend_from_slice(&1_000_000i64.to_le_bytes());
    data.extend_from_slice(&[0u8; 32]);

    let api = TesseractAPI::new();
    match api.init_5(&data, data.len() as i32, "eng", 3, &[]) {
        Err(TesseractError::Exception(description)) => {
            assert!(description.contains("length_error"), "{}", description);
        }
        Err(TesseractError::InitError) => {}
        other => panic!("unexpected result: {:?}", other),
    }

    api.init(get_tessdata_dir(), "eng")
        .expect("init after the exception failed");
    recognize_sample(&api);
}

/// The same failure on several threads at once, each with its own engine.
#[test]
fn test_tesseract_exception_on_spawned_threads() {
    let threads: Vec<_> = (0..4)
        .map(|_| {
            thread::spawn(|| {
                let api = create_api_with_image();
                for _ in 0..3 {
                    // What comes back is checked in
                    // test_detect_os_without_legacy_model.
                    let _ = api.detect_os();
                    recognize_sample(&api);
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().expect("a thread failed");
    }
}
