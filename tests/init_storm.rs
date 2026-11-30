//! Temporary: reproduces `init()` failures on FreeBSD. Not for master.
//!
//! The `storm_NN` tests do what the first tests of every other test binary
//! do: the harness starts as many of them as there are CPUs, and each one
//! creates an API and loads `eng`. `barrier_storm` starts the calls from
//! `STORM_THREADS` threads at the same moment.

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Barrier};
use tesseract_rs::TesseractAPI;

fn tessdata_dir() -> PathBuf {
    match std::env::var("TESSDATA_PREFIX") {
        Ok(dir) => PathBuf::from(dir),
        Err(_) => tesseract_rs::default_tessdata_dir().expect("no default tessdata directory"),
    }
}

fn report(line: &str) {
    eprintln!("{line}");
    if let Ok(path) = std::env::var("STORM_LOG") {
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(file, "{line}");
        }
    }
}

#[test]
fn version() {
    eprintln!("TESSERACT-VERSION {}", TesseractAPI::version());
    eprintln!("TESSDATA-DIR {}", tessdata_dir().display());
}

fn try_init(tag: &str) -> bool {
    let dir = tessdata_dir();
    let api = TesseractAPI::new();
    match api.init(dir.to_str().unwrap(), "eng") {
        Ok(()) => true,
        Err(error) => {
            // What does the file look like to this thread right now, and
            // does a second attempt work?
            let file = dir.join("eng.traineddata");
            let size = std::fs::metadata(&file).map(|m| m.len());
            let read = std::fs::read(&file).map(|d| d.len());
            let retry = TesseractAPI::new()
                .init(dir.to_str().unwrap(), "eng")
                .is_ok();
            report(&format!(
                "STORM-FAIL pid={} tag={tag} error={error:?} size={size:?} read={read:?} retry_ok={retry}",
                std::process::id()
            ));
            false
        }
    }
}

macro_rules! storm_tests {
    ($($name:ident),*) => {
        $(
            #[test]
            fn $name() {
                assert!(try_init(stringify!($name)));
            }
        )*
    };
}

storm_tests!(
    storm_00, storm_01, storm_02, storm_03, storm_04, storm_05, storm_06, storm_07, storm_08,
    storm_09, storm_10, storm_11
);

#[test]
fn barrier_storm() {
    let threads: usize = std::env::var("STORM_THREADS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8);
    let barrier = Arc::new(Barrier::new(threads));
    let handles: Vec<_> = (0..threads)
        .map(|i| {
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                barrier.wait();
                try_init(&format!("barrier{i}"))
            })
        })
        .collect();
    let failed = handles
        .into_iter()
        .map(|h| h.join().unwrap())
        .filter(|ok| !ok)
        .count();
    assert_eq!(failed, 0, "{failed} of {threads} init() calls failed");
}
