//! `init()` from several threads at the same moment, as the first thing the
//! process does with Tesseract.
//!
//! This has a test binary to itself on purpose. On FreeBSD the first
//! `fopen()` calls of a process could give the same `FILE` to two threads,
//! and one of them then failed to load a traineddata file that was there.
//! In a binary with other tests, some of them would have opened files
//! before this one started.

mod common;
use common::get_tessdata_dir;
use std::sync::{Arc, Barrier};
use tesseract_rs::TesseractAPI;

#[test]
fn test_init_from_many_threads_at_once() {
    const THREADS: usize = 8;

    let tessdata_dir = get_tessdata_dir();
    let barrier = Arc::new(Barrier::new(THREADS));
    let handles: Vec<_> = (0..THREADS)
        .map(|_| {
            let barrier = Arc::clone(&barrier);
            let tessdata_dir = tessdata_dir.clone();
            std::thread::spawn(move || {
                barrier.wait();
                let api = TesseractAPI::new();
                api.init(tessdata_dir.to_str().unwrap(), "eng")
            })
        })
        .collect();

    for handle in handles {
        handle
            .join()
            .unwrap()
            .expect("init() failed although the traineddata is there");
    }
}
