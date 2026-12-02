# tesseract-rs

`tesseract-rs` is a Rust binding for Tesseract OCR with built-in compilation of Tesseract and Leptonica libraries. This project aims to provide a safe and idiomatic Rust interface to Tesseract's functionality while handling the complexity of compiling the underlying C++ libraries.

## Features

- Safe Rust bindings for Tesseract OCR
- Built-in compilation of Tesseract and Leptonica, or linking an installed Tesseract found through pkg-config or vcpkg
- Automatic download of Tesseract training data (English and Turkish unless you choose other languages), verified against pinned checksums
- High-level Rust API for common OCR tasks
- C++ exceptions from Tesseract are returned as errors
- Caching of compiled libraries for faster subsequent builds
- Support for multiple operating systems (Linux, macOS, Windows, FreeBSD, Android)
- Optional embedded tessdata for single-binary deployment

## Installation

Add this to your `Cargo.toml`:

```toml
[dependencies]
tesseract-rs = { version = "0.6.0", features = ["build-tesseract"] }
```

For single-binary deployment with embedded tessdata:

```toml
[dependencies]
tesseract-rs = { version = "0.6.0", features = ["embed-tessdata"] }
```

By default the languages the build downloads are embedded: English and Turkish, or the ones in `TESSERACT_RS_TESSDATA_LANGUAGES`. To embed other languages than the build downloads, set the `TESSERACT_EMBED_LANGUAGES` environment variable during build:

```bash
# Embed only English
TESSERACT_EMBED_LANGUAGES=eng cargo build --features embed-tessdata

# Embed multiple languages
TESSERACT_EMBED_LANGUAGES=eng,fra,deu cargo build --features embed-tessdata
```

Any language from the top level of [tessdata_best](https://github.com/tesseract-ocr/tessdata_best) (`deu`, `chi_sim`, ...) can be listed, or of the repository selected with `TESSERACT_RS_TESSDATA_VARIANT`. Files that are not in the tessdata directory yet are downloaded during the build, and the build fails if a listed language cannot be found. To embed your own model, place `<name>.traineddata` in the tessdata directory and list `<name>`.

### Cargo features

| Feature | Effect |
| --- | --- |
| `build-tesseract` (default) | `bundled` and `download` together |
| `bundled` | Compiles the bundled Leptonica and Tesseract sources. Without `download` the sources and the traineddata have to be on disk (see [Building without network access](#building-without-network-access)) |
| `openmp` | Enables OpenMP for the bundled build. Enables `bundled` |
| `gomp-static` | Enables `openmp` and statically links GCC's OpenMP runtime on Linux |
| `download` | Lets the build download the sources and the traineddata that are not on disk |
| `use-system-tesseract` | Links a system-installed Tesseract instead of compiling the bundled sources. It is found through pkg-config, and through vcpkg on MSVC targets. Needs a C++ compiler for the [wrappers that catch exceptions](#c-exceptions) |
| `embed-tessdata` | Embeds traineddata in the binary. Enables `build-tesseract` |

One of `bundled` and `use-system-tesseract` has to be enabled. When both are enabled, `use-system-tesseract` is used. `embed-tessdata` enables `bundled` and `download` in either case.

### OpenMP for bundled Tesseract

Enable the `openmp` Cargo feature to use parallel OCR in the bundled build.
In our benchmark, OpenMP reduced recognition wall-clock time by about 30 to
40% while using more CPU. The gain depends on the workload. The build fails
if CMake cannot detect OpenMP for the chosen compiler.

#### OpenMP runtime linking during development

Install the OpenMP development files for the compiler that builds the bundled
Tesseract. GCC uses `libgomp`, and Clang typically uses LLVM's `libomp`.

| System | LLVM OpenMP for Clang | GNU OpenMP for GCC |
| --- | --- | --- |
| Debian / Ubuntu (including WSL) | `libomp-dev` | Included with `build-essential` |
| Fedora | `libomp-devel` | Included with `gcc-c++` via `gcc` |
| openSUSE Tumbleweed | `libomp-devel` | Included with the GCC toolchain via `libgomp1` |
| Arch Linux | `openmp` | Install `libgomp` alongside `base-devel` |
| Alpine Linux | `openmp-dev` | Included with `build-base` via `gcc` |
| macOS (Apple Clang) | `brew install libomp` | |
| FreeBSD (base Clang) | Included in the base system on amd64, arm64, and other supported architectures | |

On Ubuntu 24.04, `libomp-dev` pulls in the headers and linker library from
`libomp-18-dev` and the runtime from `libomp5-18`. For GCC, `libgcc-13-dev`
provides `libgomp.so` for linking, and `libgomp1` provides the shared runtime.

Homebrew's `libomp` is keg-only. If CMake has trouble finding it, set
`OpenMP_ROOT="$(brew --prefix libomp)"` when running Cargo.

To troubleshoot OpenMP detection, check `OpenMP_CXX_FLAGS` and the resolved
`OpenMP_<name>_LIBRARY` entry in Tesseract's `CMakeCache.txt`.

On Linux with GCC, enable `gomp-static` to link `libgomp.a` from the GCC
development toolchain. This enables OpenMP and gives the executable no shared
`libgomp` dependency. For example, build the CLI with
`CC=gcc CXX=g++ cargo build --release -p tesseract-rs-cli --features gomp-static`.

#### OpenMP runtime deployment

If the executable links OpenMP dynamically, the destination machine must
be able to load the shared runtime.

For Windows MSVC, Tesseract uses LLVM OpenMP. Place the matching
`libomp140.<arch>.dll` beside the executable (`libomp140.x86_64.dll` for x64
or `libomp140.aarch64.dll` for ARM64).

Be advised that the libomp included with MSVC is non-redistributable [MSVC OpenMP options](https://learn.microsoft.com/en-us/cpp/build/reference/openmp-enable-openmp-2-0-support). You will need to build your own from
[upstream LLVM](https://openmp.llvm.org/Building.html), or scavenge a prebuilt one from open source projects you trust, possibly Gufo: [Building Gufo](https://github.com/gufo-org/gufo/blob/main/BUILD-WINDOWS.md)

`libomp` for Windows does in turn depend on the Microsoft Visual C++ runtime. The recommended way to provide it to users is to install the
[Microsoft Visual C++ Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist) on their system. You may need
to provide an installer that checks if it needs to be installed and does so if necessary.
Visual Studio will provide both `libomp` and the Microsoft Visual C++ runtime for local development.

On Linux and macOS, declare the matching shared runtime as a package dependency
or tell users which runtime package to install. Inspect the final executable
with `ldd` on Linux or `otool -L` on macOS to see its shared dependencies.

| System | LLVM OpenMP runtime | GNU OpenMP runtime |
| --- | --- | --- |
| Debian 13 | `libomp5-19` | `libgomp1` |
| Ubuntu 24.04 (including WSL) | `libomp5-18` | `libgomp1` |
| Fedora | `libomp` | `libgomp` |
| openSUSE Tumbleweed | Included in the matching `libomp<N>-devel` package (for example, `libomp23-devel`) | `libgomp1` |
| Arch Linux | `openmp` | `libgomp` |
| Alpine Linux | `openmp` | `libgomp` |
| macOS (Apple Clang) | Homebrew `libomp` | |
| FreeBSD (base Clang) | Included in the base system on supported architectures | |

For versioned packages, install the runtime that provides the library required
by your executable. The Debian and Ubuntu rows show the defaults for those releases.

## Using a system-installed Tesseract

Instead of compiling the bundled Tesseract/Leptonica sources (minutes), you
can link against a system-installed Tesseract with the `use-system-tesseract`
feature. The build then locates `tesseract.pc` via pkg-config, or on Windows
the `tesseract` port of vcpkg:

```toml
[dependencies]
tesseract-rs = { version = "0.6.0", default-features = false, features = ["use-system-tesseract"] }
```

```bash
# macOS
brew install tesseract

# Debian/Ubuntu
sudo apt install libtesseract-dev libleptonica-dev

# Windows (MSVC), see below
vcpkg install tesseract:x64-windows-static-md
```

`TESSDATA_PREFIX` or a tessdata directory passed to `init()` is still used to
locate language data. A system build downloads no traineddata, so
`default_tessdata_dir()` names a directory that nothing was put into. To run
the tests of this crate in system mode, set `TESSDATA_PREFIX` to a directory
that holds `eng.traineddata` and `tur.traineddata`.

The crate compiles its wrappers against the `capi.h` of the installed
Tesseract, so a release that lacks one of the functions it uses fails to
build. CI runs the tests against the Tesseract that Ubuntu, Homebrew and vcpkg
ship, currently 5.5.

With `default-features = false` the build script depends on the `pkg-config`,
`vcpkg` and `cc` crates, five crates with the two that `cc` uses. CMake and
the HTTP client are not compiled. `embed-tessdata` brings them back, because
it enables `build-tesseract`.

This mode needs a C++17 compiler as well. The crate compiles one small C++
file against the headers of the installed Tesseract (see
[C++ exceptions](#c-exceptions)). `CXX` and `CXXFLAGS` apply to it. Use the
compiler and the C++ runtime that the installed Tesseract was built with. On
MSVC targets the file is compiled against the C runtime of the Rust build,
which is also the one of the vcpkg triplet.

### Windows

On MSVC targets the build first looks for the `tesseract` port in a
[vcpkg](https://vcpkg.io) installation. It links the port together with the
ports it depends on (Leptonica, the image libraries, libarchive, curl and
their dependencies) and the Windows libraries those need:

```powershell
vcpkg install tesseract:x64-windows-static-md
$env:VCPKG_ROOT = "C:\path\to\vcpkg"
cargo build
```

The triplet has to match the C runtime of the Rust build. It is chosen the
way the [`vcpkg` crate](https://docs.rs/vcpkg) chooses it, so other crates
that take their libraries from vcpkg look in the same place:

| Build | Triplet | Linked |
| --- | --- | --- |
| default | `x64-windows-static-md` | static libraries, C runtime from DLLs |
| `-C target-feature=+crt-static` | `x64-windows-static` | static libraries, static C runtime |
| `VCPKGRS_DYNAMIC=1` | `x64-windows` | Tesseract and its dependencies as DLLs |

The names start with `arm64` on `aarch64-pc-windows-msvc` and with `x86` on
32-bit targets. `VCPKGRS_TRIPLET` names a triplet directly. The build stops
if that name says the triplet is built against another C runtime than the
Rust code. Without that the link would fail in one direction, and in the
other it would succeed and leave two C runtimes in the program. A triplet
with a name of its own is not checked. `VCPKGRS_DISABLE=1` skips vcpkg.

With `VCPKGRS_DYNAMIC` the DLLs are copied into cargo's build directory, where
`cargo run` and `cargo test` find them. A program you ship needs them next to
its executable.

vcpkg is found through `VCPKG_ROOT`, or through the user-wide integration
that `vcpkg integrate install` sets up. A Visual Studio developer prompt can
set `VCPKG_ROOT` to the vcpkg that comes with Visual Studio, so set it again
there if yours is another one. On GitHub's Windows runners vcpkg is in
`VCPKG_INSTALLATION_ROOT`. Only the `installed` directory of that vcpkg is
read. A `vcpkg_installed` directory that vcpkg creates next to a `vcpkg.json`
manifest is not found.

When vcpkg has no Tesseract for the triplet, the build asks pkg-config as on
the other platforms. pkg-config does not say whether a `.lib` is a static
library, so set `TESSERACT_STATIC=1` or `PKG_CONFIG_ALL_STATIC=1` when it is.
The `tesseract.pc` that vcpkg installs leaves out libarchive and curl, which
is why a static vcpkg tree only links through the vcpkg lookup. If both
lookups fail, the error shows the `vcpkg install` command for the triplet of
the build.

## Command-line tool

The workspace also ships `tesseract-rs-cli`, a small OCR command-line tool:

```sh
cargo install tesseract-rs-cli            # bundled Tesseract
cargo install tesseract-rs-cli --no-default-features --features use-system-tesseract   # system Tesseract

tesseract-rs image.png
tesseract-rs -l eng+tur --psm 6 -o hocr scanned.png
```

## System Requirements

To build this crate, you need:

- A C++17 compiler (e.g., gcc, clang, MSVC)
- CMake, for the bundled build (`bundled`)
- Network access when the build has to download sources or traineddata (`download`)
- Rust 1.88 or later

## Environment Variables

The following environment variables affect the build and test process:

### Build Variables

- `CARGO_CLEAN`: If set, removes the cached build for the current target before building
- `RUSTC_WRAPPER`: When it names sccache, the `cc` crate compiles the C++ wrappers through it. The CMake builds of Leptonica and Tesseract do not go through it on Linux, macOS and FreeBSD
- `CC`, `CXX`, `CFLAGS`, `CXXFLAGS`: The C and C++ compilers and extra flags for the bundled build, in the forms the `cc` crate understands (including per-target names such as `CXX_aarch64_unknown_linux_gnu`)
- `CXXSTDLIB`, `CXXSTDLIB_<target>`: The C++ runtime library to link, for example `stdc++` or `c++`. Defaults to libc++ on Apple targets, FreeBSD and OpenBSD, to `c++_shared` on Android, to none on MSVC and to libstdc++ elsewhere
- `MACOSX_DEPLOYMENT_TARGET`: The macOS version to build for. Tesseract needs 10.15 or later, so lower values are raised to 10.15 with a build warning
- `TESSERACT_RS_CACHE_DIR`: Absolute path of the cache directory. Overrides the per-user default described below
- `HOME` (`USER` if unset) on macOS, Linux and FreeBSD, `APPDATA` (`USERPROFILE` if unset) on Windows: Used for the default cache directory location. Other systems have no per-user default
- `TESSERACT_RS_TESSDATA_LANGUAGES`: Comma-separated languages whose traineddata the bundled build downloads (default: `eng,tur`)
- `TESSERACT_RS_TESSDATA_VARIANT`: The models to download: `best` (default), `fast` or `standard` (see [Languages and models](#languages-and-models))
- `TESSERACT_EMBED_LANGUAGES`: Comma-separated languages to embed with the `embed-tessdata` feature (default: the languages in `TESSERACT_RS_TESSDATA_LANGUAGES`)
- `TESSERACT_RS_LEPTONICA_SRC`, `TESSERACT_RS_TESSERACT_SRC`: Absolute path of a source directory or zip archive to build from instead of downloading (see [Building without network access](#building-without-network-access))
- `TESSERACT_RS_MIRROR`: Base URL of a mirror that every download is tried from first (see [Download locations and mirrors](#download-locations-and-mirrors))
- `TESSERACT_RS_SKIP_TESSDATA`: Set to `1` to download no traineddata during the build. With `embed-tessdata` the languages to embed must then already be in the `tessdata` directory
- `VCPKG_ROOT`, `VCPKGRS_TRIPLET`, `VCPKGRS_DYNAMIC`, `VCPKGRS_DISABLE`, `VCPKGRS_NO_TESSERACT`: Where and how `use-system-tesseract` looks for Tesseract in vcpkg on Windows (see [Windows](#windows))
- `TESSERACT_STATIC`, `PKG_CONFIG_ALL_STATIC` and the other variables of the `pkg-config` crate: How `use-system-tesseract` links the library pkg-config finds (see [Windows](#windows))
- `ANDROID_NDK_HOME`, `ANDROID_NDK_ROOT`, `ANDROID_NDK`, `NDK_HOME`, `CMAKE_TOOLCHAIN_FILE`, `CMAKE_GENERATOR`: See [Android](#android)

### Test Variables

- `TESSDATA_PREFIX` (Optional): Path to override the default tessdata directory. If not set, the crate will use its default cache directory.

## Cache and Data Directories

The crate uses the following directory structure based on your operating system:

- macOS: `~/Library/Application Support/tesseract-rs`
- Linux: `~/.tesseract-rs`
- FreeBSD: `~/.tesseract-rs`
- Windows: `%APPDATA%/tesseract-rs`

Set `TESSERACT_RS_CACHE_DIR` to an absolute path to use another location, for
example a directory your CI already caches:

```sh
TESSERACT_RS_CACHE_DIR="$PWD/target/tesseract-rs" cargo build
```

If the per-user directory cannot be determined or created, as in a sandboxed
build without a writable home directory, the build keeps everything in cargo's
`OUT_DIR` and prints a warning. Nothing is shared between builds in that case.

The cache includes:

- Compiled Tesseract and Leptonica libraries
- Downloaded training data in `tessdata` (`tessdata_fast` or `tessdata_standard` for the other variants, see [Languages and models](#languages-and-models)): eng.traineddata and tur.traineddata for bundled builds, or the languages in `TESSERACT_RS_TESSDATA_LANGUAGES`, plus any language listed in `TESSERACT_EMBED_LANGUAGES` when `embed-tessdata` is enabled
- Third-party source code

The training data files are downloaded during the build process. You don't need to manually set up the tessdata directory unless you want to use a custom location.

Set `TESSERACT_RS_SKIP_TESSDATA=1` if the build should not download them, for example when it has no network access or the program ships its own traineddata.

The compiled library does not contain this location. `default_tessdata_dir()` works it out again when the program runs, from `TESSERACT_RS_CACHE_DIR`, `HOME` or `APPDATA` in the program's environment. If the build used `TESSERACT_RS_CACHE_DIR`, set it for the program too, pass the directory to `init()`, or set `TESSDATA_PREFIX`.

Sources and compiled libraries are kept under `build/<crate version>/`, with one subdirectory per target (for example `x86_64-unknown-linux-gnu`). Different versions of this crate, different targets and, on Windows, different C runtimes therefore do not share build output. Compiler settings taken from the environment (`CC`, `CFLAGS`, ...) are not part of that layout, so run a build with `CARGO_CLEAN=1` after changing them. Directories that belong to versions you no longer use can be deleted. The tessdata directories are shared by all of them.

### Languages and models

`TESSERACT_RS_TESSDATA_LANGUAGES` lists the languages to download, and `TESSERACT_RS_TESSDATA_VARIANT` selects the models:

```sh
TESSERACT_RS_TESSDATA_LANGUAGES=eng,deu,chi_sim TESSERACT_RS_TESSDATA_VARIANT=fast cargo build
```

| Variant | Repository | Directory in the cache |
| --- | --- | --- |
| `best` (default) | [tessdata_best](https://github.com/tesseract-ocr/tessdata_best) | `tessdata` |
| `fast` | [tessdata_fast](https://github.com/tesseract-ocr/tessdata_fast) | `tessdata_fast` |
| `standard` | [tessdata](https://github.com/tesseract-ocr/tessdata) | `tessdata_standard` |

`fast` is smaller and quicker at some cost in accuracy. `standard` also contains the models of the legacy engine, which the bundled Tesseract is built with. A language code is the name of a `<code>.traineddata` file at the top level of the repository.

Each variant has a directory of its own, so the models of one are never used by a build that asked for another. `default_tessdata_dir()` returns the directory of the variant the crate was built with, and `embed-tessdata` embeds from it.

## Testing

The project includes several integration tests that verify OCR functionality. To run the tests:

```bash
cargo test
```

Note: Setting `TESSDATA_PREFIX` is optional. If not set, the tests will use the default tessdata directory in the cache location. The tests are written for the default languages and models, and a few of them fail with the `fast` or `standard` models. If you want to use a custom tessdata directory, you can set it:

```bash
# Linux/macOS
export TESSDATA_PREFIX=/path/to/custom/tessdata

# Windows (PowerShell)
$env:TESSDATA_PREFIX="C:\path\to\custom\tessdata"
```

The tests are in `tests/`; `tests/integration_test.rs` has the OCR tests on the images below.

Test images are located in the `tests/test_images/` directory:

- `sample_text.png`: English text sample
- `multilang_sample.png`: Mixed English and Turkish text
- Additional test images can be added to this directory

## Usage

Here's a basic example of how to use `tesseract-rs`:

```rust
use std::error::Error;
use std::path::PathBuf;
use tesseract_rs::{default_tessdata_dir, TesseractAPI};

fn main() -> Result<(), Box<dyn Error>> {
    let api = TesseractAPI::new();

    // TESSDATA_PREFIX if it is set, otherwise the directory the build
    // downloaded the traineddata files into.
    let tessdata_dir = std::env::var_os("TESSDATA_PREFIX")
        .map(PathBuf::from)
        .or_else(default_tessdata_dir)
        .ok_or("no tessdata directory")?;
    api.init(tessdata_dir.to_str().unwrap(), "eng")?;

    let width = 24;
    let height = 24;
    let bytes_per_pixel = 1;
    let bytes_per_line = width * bytes_per_pixel;

    // Initialize image data with all white pixels
    let mut image_data = vec![255u8; width * height];

    // Draw number 9 with clearer distinction
    for y in 4..19 {
        for x in 7..17 {
            // Top bar
            if y == 4 && x >= 8 && x <= 15 {
                image_data[y * width + x] = 0;
            }
            // Top curve left side
            if y >= 4 && y <= 10 && x == 7 {
                image_data[y * width + x] = 0;
            }
            // Top curve right side
            if y >= 4 && y <= 11 && x == 16 {
                image_data[y * width + x] = 0;
            }
            // Middle bar
            if y == 11 && x >= 8 && x <= 15 {
                image_data[y * width + x] = 0;
            }
            // Bottom right vertical line
            if y >= 11 && y <= 18 && x == 16 {
                image_data[y * width + x] = 0;
            }
            // Bottom bar
            if y == 18 && x >= 8 && x <= 15 {
                image_data[y * width + x] = 0;
            }
        }
    }

    // Set the image data
    api.set_image(
        &image_data,
        width.try_into().unwrap(),
        height.try_into().unwrap(),
        bytes_per_pixel.try_into().unwrap(),
        bytes_per_line.try_into().unwrap(),
    )?;

    // Set whitelist for digits only
    api.set_variable("tessedit_char_whitelist", "0123456789")?;

    // Set PSM mode to single character
    api.set_variable("tessedit_pageseg_mode", "10")?;

    // Get the recognized text
    let text = api.get_utf8_text()?;
    println!("Recognized text: {}", text.trim());

    Ok(())
}
```

## Embedded Tessdata Usage

When using the `embed-tessdata` feature, tessdata files are embedded directly into your binary, eliminating the need to ship separate tessdata files:

```rust
use tesseract_rs::TesseractAPI;
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let api = TesseractAPI::new();
    
    // Initialize with embedded tessdata - no external files needed!
    api.init_embedded("eng")?;
    
    // Check what languages are available
    let available_languages = api.embedded_languages();
    println!("Available embedded languages: {:?}", available_languages);
    
    let width = 24;
    let height = 24;
    let bytes_per_pixel = 1;
    let bytes_per_line = width * bytes_per_pixel;

    // Create simple test image
    let mut image_data = vec![255u8; width * height];
    
    // Draw a simple "9"
    for y in 4..19 {
        for x in 7..17 {
            if y == 4 && x >= 8 && x <= 15 {
                image_data[y * width + x] = 0;
            }
            if y >= 4 && y <= 10 && x == 7 {
                image_data[y * width + x] = 0;
            }
            if y >= 4 && y <= 11 && x == 16 {
                image_data[y * width + x] = 0;
            }
            if y == 11 && x >= 8 && x <= 15 {
                image_data[y * width + x] = 0;
            }
            if y >= 11 && y <= 18 && x == 16 {
                image_data[y * width + x] = 0;
            }
            if y == 18 && x >= 8 && x <= 15 {
                image_data[y * width + x] = 0;
            }
        }
    }

    api.set_image(
        &image_data,
        width.try_into().unwrap(),
        height.try_into().unwrap(),
        bytes_per_pixel.try_into().unwrap(),
        bytes_per_line.try_into().unwrap(),
    )?;

    api.set_variable("tessedit_char_whitelist", "0123456789")?;
    api.set_variable("tessedit_pageseg_mode", "10")?;

    let text = api.get_utf8_text()?;
    println!("Recognized text: {}", text.trim());

    Ok(())
}
```

## Advanced Usage

The API provides additional functionality for more complex OCR tasks, including thread-safe operations:

```rust
use tesseract_rs::{default_tessdata_dir, TesseractAPI};
use std::sync::Arc;
use std::thread;
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let tessdata_dir = default_tessdata_dir().ok_or("no tessdata directory")?;
    let api = TesseractAPI::new();

    // Initialize the main API
    api.init(tessdata_dir.to_str().unwrap(), "eng")?;
    api.set_variable("tessedit_pageseg_mode", "1")?;

    // Load and prepare image data
    let (image_data, width, height) = load_test_image("sample_text.png")?;

    // Share image data across threads
    let image_data = Arc::new(image_data);
    let mut handles = vec![];

    // Spawn multiple threads for parallel OCR processing
    for _ in 0..3 {
        let api_clone = api.try_clone()?; // Clone the API with all configurations
        let image_data = Arc::clone(&image_data);

        let handle = thread::spawn(move || {
            // Set image in each thread
            let res = api_clone.set_image(
                &image_data,
                width as i32,
                height as i32,
                3,
                3 * width as i32,
            );
            assert!(res.is_ok());

            // Perform OCR in parallel
            let text = api_clone.get_utf8_text()
                .expect("Failed to get text");
            println!("Thread result: {}", text);
        });
        handles.push(handle);
    }

    // Wait for all threads to complete
    for handle in handles {
        handle.join().unwrap();
    }

    Ok(())
}

// Helper function to load test image
fn load_test_image(filename: &str) -> Result<(Vec<u8>, u32, u32), Box<dyn Error>> {
    let img = image::open(filename)?
        .to_rgb8();
    let (width, height) = img.dimensions();
    Ok((img.into_raw(), width, height))
}
```

## C++ exceptions

Tesseract is C++ and some of its failures are C++ exceptions. Its C API does not catch them, and an exception that reaches Rust code is undefined behaviour; in practice the process aborts. This crate therefore calls Tesseract through wrappers (`src/shim.cpp`) that catch every exception.

A function that returns `Result` returns `TesseractError::Exception` when that happens. The text is the type of the exception and its message:

```rust
let api = TesseractAPI::new();
// The directory does not exist, so init() fails with InitError.
let _ = api.init("/no/such/tessdata", "eng");

match api.get_available_languages() {
    Ok(languages) => println!("{languages:?}"),
    // Tesseract walks the directory with std::filesystem, which throws:
    // "std::filesystem::filesystem_error: filesystem error: ... No such file or directory"
    Err(TesseractError::Exception(description)) => eprintln!("{description}"),
    Err(error) => eprintln!("{error}"),
}
```

Tesseract 5.5.5, the bundled version, throws there, and in `init()` when `TESSDATA_PREFIX` names a path that cannot be examined, such as one inside a directory the user may not enter. Older versions throw in more places: 5.5.2 also does in `detect_os()` with a model that has no legacy engine, and in `init_5()` with data that is not a traineddata file. In all of these cases the same `TesseractAPI` can be used again afterwards. Tesseract does not promise that for every exception, so create a new one when in doubt.

`TesseractAPI::new()`, `TesseractAPI::version()` and `TessMonitor::new()` have no error to return and panic instead. For the two constructors an exception means that memory ran out. Dropping a value ignores an exception.

Some failures are not exceptions and still end the process: an assertion inside Tesseract (`ASSERT_HOST`) calls `abort()`, and so does an exception thrown from a C++ destructor.

`TesseractError` is `#[non_exhaustive]`, so a `match` on it needs a wildcard arm.

## Building

The crate will automatically download and compile Tesseract and Leptonica during the build process. This may take some time on the first build, but subsequent builds will use the cached libraries. Failed downloads are tried again, and from other locations (see [Download locations and mirrors](#download-locations-and-mirrors)).

To clean the cache and force a rebuild:

```bash
CARGO_CLEAN=1 cargo build
```

### Compiler and C++ runtime

The bundled build uses the C and C++ compilers the `cc` crate selects for the target: `CC` and `CXX` when they are set, otherwise the default for the target, including cross compilers such as `aarch64-linux-gnu-g++`. `CFLAGS` and `CXXFLAGS` are passed on.

The C++ runtime that gets linked is libc++ on Apple targets, FreeBSD and OpenBSD, none on MSVC and libstdc++ elsewhere, including musl. On Android it is the shared libc++ of the NDK (see [Android](#android)). Set `CXXSTDLIB` to link another one. To build with clang and libc++ on Linux:

```bash
CC=clang CXX=clang++ CXXFLAGS=-stdlib=libc++ CXXSTDLIB=c++ cargo build
```

Versions up to 0.4.x chose the compiler themselves: `g++` on Linux, and `clang++` with libc++ on musl or when `CC` contained "clang". If you relied on that, set the variables above.

The compiler is not part of the cache layout. Run a build with `CARGO_CLEAN=1` after changing it.

### Verification of downloads

Everything the build downloads is checked before it is used:

- Traineddata comes from a fixed commit of its repository, and each file has to match the SHA-256 that this crate lists for it in `build/tessdata_checksums.rs`.
- The Leptonica and Tesseract sources are the archives of the release tags. Their contents are checked, not the archive file: the build computes a SHA-256 over the paths and contents of the files in the archive and compares it with the value in `build.rs`. An archive that is packed again with the same files still passes.

A download that does not match is deleted, and the next location is tried (see [Download locations and mirrors](#download-locations-and-mirrors)). The message of a build that stops lists the expected and the actual digest for each location. A language that the repository does not have stops the build before anything is requested.

What is already on disk is not checked: sources named by `TESSERACT_RS_LEPTONICA_SRC` and `TESSERACT_RS_TESSERACT_SRC`, a source directory that exists in the cache (`build/<crate version>/third_party/leptonica` and `tesseract`), and `<lang>.traineddata` files that exist in the tessdata directory. Whoever places them there, for example a packager who fills the cache before the build, decides what they contain.

A source directory that the build downloaded itself is the exception. The build records the digest of what it unpacked in a file next to the directory, `third_party/leptonica.digest` and `third_party/tesseract.digest`. When a later build pins another digest, because the bundled version changed while the crate version did not, it downloads the sources again and compiles the libraries anew. A directory without that file is used as it is.

`scripts/source-digest.py` prints the digest for a source archive or an unpacked tree, and `scripts/update-tessdata-checksums.sh` regenerates the traineddata list.

### Download locations and mirrors

Each file has more than one location, and the build tries them in order. It moves on to the next one when a location still fails after four attempts, when it answers with a status such as 404 or 403, and when its file fails the verification. Every download is verified, so it does not matter which location delivers a file. When all of them fail, the message lists each location with its reason.

| Download | Locations |
| --- | --- |
| Sources | `github.com/<owner>/<project>/archive/refs/tags/<version>.zip`, then the same archive from `codeload.github.com`, the host that URL redirects to |
| Traineddata | `raw.githubusercontent.com`, then `cdn.jsdelivr.net` |

jsDelivr serves no file above 20 MB. All models of the `best` and `fast` variants are smaller. In the `standard` variant `chi_sim`, `chi_tra`, `deu_latf`, `eng`, `fin`, `jpn` and `nld` are larger, so jsDelivr cannot deliver them and only the first location can.

`TESSERACT_RS_MIRROR` names a base URL that is tried before these, for example a file server in a company network:

```sh
TESSERACT_RS_MIRROR=https://files.example.com/tesseract-rs cargo build
```

The build requests these paths below the base URL:

```
leptonica-<version>.zip
tesseract-<version>.zip
tessdata_best/<lang>.traineddata
tessdata_fast/<lang>.traineddata
tessdata/<lang>.traineddata
```

The archives are the ones GitHub generates for the release tags. The traineddata directories carry the names of the repositories, so the `standard` models are in `tessdata`. `scripts/fill-mirror.sh` downloads the versions this crate pins into a directory with that layout and checks them. It takes the traineddata selection from the same variables as the build:

```sh
scripts/fill-mirror.sh /srv/www/tesseract-rs
TESSERACT_RS_TESSDATA_VARIANT=fast TESSERACT_RS_TESSDATA_LANGUAGES=eng,deu scripts/fill-mirror.sh /srv/www/tesseract-rs
```

Any static file server can serve the directory. Files from a mirror are verified like every other download, and a file the mirror does not have or that does not match comes from the built-in locations.

### Building without network access

The build downloads the Leptonica and Tesseract sources and the traineddata files. Each download can be replaced or switched off:

```bash
TESSERACT_RS_LEPTONICA_SRC=/path/to/leptonica-1.87.0 \
TESSERACT_RS_TESSERACT_SRC=/path/to/tesseract-5.5.5.zip \
TESSERACT_RS_SKIP_TESSDATA=1 \
cargo build
```

Each source variable takes the absolute path of an unpacked source tree, or of a zip archive with a single top-level directory as GitHub produces them. A directory is used where it is and is not modified.

The bindings are written against Leptonica 1.87.0 and Tesseract 5.5.5. Other versions are not tested and may not build, in particular on Windows, where the build looks for the library names of these versions.

Libraries built from supplied sources are cached separately from the ones built from the downloaded sources. Run a build with `CARGO_CLEAN=1` after changing what the variables point to.

A build that has no writable home directory either can set `TESSERACT_RS_CACHE_DIR`, or leave the cache in cargo's `OUT_DIR` (see [Cache and Data Directories](#cache-and-data-directories)).

A build that never downloads can leave out the `download` feature. The HTTP client and its TLS stack, most of the build script's dependencies, are not compiled then:

```toml
[dependencies]
tesseract-rs = { version = "0.6.0", default-features = false, features = ["bundled"] }
```

Without `download` the sources have to be named by the two variables or be in the cache directory already, as `build/<crate version>/third_party/leptonica` and `tesseract`. The traineddata has to be in the tessdata directory, unless `TESSERACT_RS_SKIP_TESSDATA` is set. When something is missing the build stops and says what it is and how to supply it.

### Static C runtime on Windows

On MSVC targets the bundled libraries are compiled against the same C runtime as your Rust code: the dynamic one (`/MD`) by default, and the static one (`/MT`) when the `crt-static` target feature is enabled:

```toml
# .cargo/config.toml
[target.x86_64-pc-windows-msvc]
rustflags = ["-C", "target-feature=+crt-static"]
```

### Android

`aarch64-linux-android`, `armv7-linux-androideabi`, `x86_64-linux-android` and `i686-linux-android` build with the Android NDK. The build takes the NDK and the API level from the C compiler that is configured for the target, so the tools that set up the NDK for Rust need nothing extra:

```bash
# cargo-ndk
cargo ndk -t arm64-v8a --platform 24 build --release

# Tauri
cargo tauri android build
```

Without such a tool, name the compilers and the linker yourself. The number in the names is the API level:

```bash
NDK_BIN="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
export CC_aarch64_linux_android="$NDK_BIN/aarch64-linux-android24-clang"
export CXX_aarch64_linux_android="$NDK_BIN/aarch64-linux-android24-clang++"
export AR_aarch64_linux_android="$NDK_BIN/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$NDK_BIN/aarch64-linux-android24-clang"
cargo build --target aarch64-linux-android
```

Leptonica and Tesseract are compiled through the CMake toolchain file of that NDK, `build/cmake/android.toolchain.cmake`. It selects the NDK's clang, and `CFLAGS` and `CXXFLAGS` are passed on. `ANDROID_NDK_HOME`, `ANDROID_NDK_ROOT`, `ANDROID_NDK` and `NDK_HOME` are only read when the compiler is not part of an NDK. If `CMAKE_TOOLCHAIN_FILE` is set, that file is used instead.

Every API level the NDK offers works. Rust itself needs 21 or later. Libraries for different levels are cached separately, for example in `aarch64-linux-android24`.

On a Windows host the libraries are built with Ninja when it is on `PATH`, and with the `make.exe` of the NDK otherwise. Set `CMAKE_GENERATOR` to use another generator.

`use-system-tesseract` is not meant for Android.

#### C++ runtime on Android

The libraries are linked against `libc++_shared.so`, the shared C++ runtime of the NDK, and the app has to contain that file next to your own library. Without it the library does not load: `dlopen failed: library "libc++_shared.so" not found`.

- Tauri adds the file to the app by itself.
- `cargo ndk` copies it to the output directory when `--link-libcxx-shared` is given.
- Otherwise copy it from `toolchains/llvm/prebuilt/<host>/sysroot/usr/lib/<triple>/` in the NDK to `jniLibs/<abi>/`.

The shared runtime is the default because the `cc` crate links it for other C++ code in the same library, and because it is the one Android [asks for](https://developer.android.com/ndk/guides/cpp-support#shared_runtimes) when an app has more than one native library.

To link the runtime into your library instead, set `CXXSTDLIB=c++_static`. Nothing has to be shipped then. Android recommends this only when all native code of the app is in a single library. The variable also applies to every other crate that compiles C++ with the `cc` crate, which keeps the library on one runtime.

#### Traineddata on Android

The build downloads traineddata to the machine it runs on, not to the device, and `default_tessdata_dir()` returns `None` on Android unless `TESSERACT_RS_CACHE_DIR` is set in the environment of the app. An app brings the files itself:

- With the `embed-tessdata` feature they are compiled into the library, and `init_embedded()` needs no files.
- Files that ship as assets can be read into memory and passed to `init_5()`.
- For `init()` the files have to be in a real directory. Assets are entries of the APK and have no path, so copy them to the files directory of the app first and pass that directory.

## Documentation

For more detailed information, please check the [API documentation](https://docs.rs/tesseract-rs).

### Bundled-build diagnostic limitations

Bundled builds disable the bitmap fonts used to caption Tesseract's diagnostic
images (`TESSERACT_DISABLE_DEBUG_FONTS`). Normal OCR results are unaffected, but
captioned diagnostic images are not fully supported. Options such as
`tessedit_dump_pageseg_images`, `textord_tabfind_show_images`, and
`devanagari_split_debugimage`, enabled through the variable/configuration APIs,
may produce uncaptioned images.
Accepting a diagnostic option does not guarantee that its output is supported.
This limitation does not apply to system builds unless their Tesseract was
configured similarly.

## License

This project is licensed under the MIT License - see the [LICENSE](LICENSE) file for details.

## Contributors

- [Cafer Can Gündoğdu](https://github.com/cafercangundogdu) — author and maintainer
- [Michael Stowe](https://github.com/mwstowe) — FreeBSD support and embedded tessdata
- [Yage](https://github.com/YageGeng) — deflate-only `zip` configuration
- [York Xiang](https://github.com/bombless) — Windows `$HOME` handling
- [Waquo](https://github.com/Waquo) — Windows build fixes, and building the bundled sources without patching them
- [Phil-Fan](https://github.com/Phil-Fan) — reuse of an installed library when the cache copy is blocked

## Contributing

We welcome contributions! Please see our [Contributing Guide](CONTRIBUTING.md) for details.

### Quick Start for Contributors

1. Fork and clone the repository
2. Install development dependencies:
   ```bash
   ./setup-hooks.sh
   ```
3. Make your changes following our commit message format
4. Run tests: `cargo test`
5. Submit a Pull Request

Our commit messages follow the [Conventional Commits](https://www.conventionalcommits.org/) specification.

## Acknowledgements

This project uses [Tesseract OCR](https://github.com/tesseract-ocr/tesseract) and [Leptonica](http://leptonica.org/). We are grateful to the maintainers and contributors of these projects.
