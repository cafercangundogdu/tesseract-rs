use criterion::{criterion_group, criterion_main, Criterion};
use std::hint::black_box;
use std::path::PathBuf;
use tesseract_rs::{TessPageIteratorLevel, TesseractAPI};

fn get_default_tessdata_dir() -> PathBuf {
    tesseract_rs::default_tessdata_dir().expect("no default tessdata directory")
}

fn benchmark_simple_ocr(c: &mut Criterion) {
    let tessdata_dir = get_default_tessdata_dir();

    c.bench_function("simple_ocr", |b| {
        let api = TesseractAPI::new();
        api.init(tessdata_dir.to_str().unwrap(), "eng").unwrap();

        // Create a simple test image (24x24 white image with a black digit)
        let width = 24;
        let height = 24;
        let mut image_data = vec![255u8; width * height];

        // Draw a simple pattern
        for y in 8..16 {
            for x in 8..16 {
                if y == 8 || y == 15 || x == 8 || x == 15 {
                    image_data[y * width + x] = 0;
                }
            }
        }

        b.iter(|| {
            api.set_image(
                black_box(&image_data),
                black_box(width as i32),
                black_box(height as i32),
                black_box(1),
                black_box(width as i32),
            )
            .unwrap();

            let _text = api.get_utf8_text().unwrap();
        });
    });
}

fn benchmark_with_variables(c: &mut Criterion) {
    let tessdata_dir = get_default_tessdata_dir();

    c.bench_function("ocr_with_variables", |b| {
        let api = TesseractAPI::new();
        api.init(tessdata_dir.to_str().unwrap(), "eng").unwrap();

        let width = 24;
        let height = 24;
        let image_data = vec![255u8; width * height];

        b.iter(|| {
            api.set_variable("tessedit_char_whitelist", "0123456789")
                .unwrap();
            api.set_variable("tessedit_pageseg_mode", "10").unwrap();

            api.set_image(
                black_box(&image_data),
                black_box(width as i32),
                black_box(height as i32),
                black_box(1),
                black_box(width as i32),
            )
            .unwrap();

            let _text = api.get_utf8_text().unwrap();
        });
    });
}

fn benchmark_api_creation(c: &mut Criterion) {
    c.bench_function("api_creation", |b| {
        b.iter(|| {
            let _api = black_box(TesseractAPI::new());
        });
    });
}

fn benchmark_api_clone(c: &mut Criterion) {
    let api = TesseractAPI::new();

    c.bench_function("api_clone", |b| {
        b.iter(|| {
            let _cloned = black_box(api.try_clone().unwrap());
        });
    });
}

/// An engine that has recognized the sample image.
fn recognized_sample() -> TesseractAPI {
    let api = TesseractAPI::new();
    api.init(get_default_tessdata_dir().to_str().unwrap(), "eng")
        .unwrap();

    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/test_images/sample_text.png"
    );
    let image = image::open(path).unwrap().to_rgb8();
    let (width, height) = image.dimensions();
    api.set_image(
        image.as_raw(),
        width as i32,
        height as i32,
        3,
        3 * width as i32,
    )
    .unwrap();
    api.recognize().unwrap();
    api
}

/// Calls that only read results. Tesseract does little work in them, so the
/// cost of getting from Rust into Tesseract and back shows here.
fn benchmark_reading_results(c: &mut Criterion) {
    let api = recognized_sample();
    let word = TessPageIteratorLevel::RIL_WORD;

    c.bench_function("iterate_words", |b| {
        b.iter(|| {
            let iterator = api.get_iterator().unwrap();
            let mut words = 0;
            loop {
                let text = iterator.get_utf8_text(word).unwrap();
                let confidence = iterator.confidence(word).unwrap();
                let bounds = iterator.get_bounding_box(word).unwrap();
                black_box((text, confidence, bounds));
                words += 1;
                if !iterator.next(word).unwrap() {
                    break;
                }
            }
            words
        });
    });

    c.bench_function("word_bounding_box", |b| {
        let iterator = api.get_iterator().unwrap();
        b.iter(|| black_box(iterator.get_bounding_box(word).unwrap()));
    });

    c.bench_function("get_page_seg_mode", |b| {
        b.iter(|| black_box(api.get_page_seg_mode().unwrap()));
    });
}

criterion_group!(
    benches,
    benchmark_simple_ocr,
    benchmark_with_variables,
    benchmark_api_creation,
    benchmark_api_clone,
    benchmark_reading_results
);
criterion_main!(benches);
