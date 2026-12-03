# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.6.1] - 2026-12-03

### Added
- The feature `openmp` compiles the bundled Tesseract with OpenMP, so that
  recognition runs on several threads. It is off by default. It costs more
  CPU time and is not faster on every machine: on an Apple M2 one page took
  1.6 s without it and 2.6 s with it. The build stops when CMake finds no
  OpenMP for the compiler, and the README lists what the build and the
  program need on each platform (#58, #89).
- The feature `gomp-static` is `openmp` with GCC's runtime linked statically.
  It needs Linux and GCC (#58).
- `tesseract-rs-cli` 0.2.1 has both features (#58).

### Changed
- sha2 is required in version 0.11.3 or later, because 0.11.2 was yanked
  (#87).

### Contributors
- The OpenMP features are by [@Waquo](https://github.com/Waquo) (#58).

## [0.6.0] - 2026-12-01

### BREAKING CHANGES
- `TesseractError` has a new variant, `Exception(String)`, and is
  `#[non_exhaustive]`. A `match` on it needs a wildcard arm (#77).
- `use-system-tesseract` needs a C++17 compiler. The crate compiles a small
  C++ file against the headers of the installed Tesseract (#77).
- The features `cc`, `cmake`, `zip`, `reqwest`, `pkg-config` and `glob` are
  gone. They only existed because optional build dependencies had those
  names, and `glob` was not used at all (#76, #85).

### Added
- C++ exceptions from Tesseract are caught before they reach Rust, where they
  ended the process. Functions that return `Result` return
  `TesseractError::Exception` with the type of the exception and its message.
  With the bundled Tesseract 5.5.5 this happens in
  `get_available_languages()` after `init()` on a directory that does not
  exist, and in `init()` when `TESSDATA_PREFIX` names a path that cannot be
  examined. `TesseractAPI::new()`, `TesseractAPI::version()` and
  `TessMonitor::new()` panic instead, and dropping a value ignores the
  exception (#77).
- The bundled build works for Android: `aarch64-linux-android`,
  `armv7-linux-androideabi`, `x86_64-linux-android` and `i686-linux-android`,
  with the NDK set up by cargo-ndk, by Tauri or through `CC_<target>`. The
  C++ runtime is `c++_shared` unless `CXXSTDLIB` says otherwise (#78).
- `use-system-tesseract` finds Tesseract in a vcpkg installation on MSVC
  targets and links it with everything it depends on. The triplet follows the
  C runtime of the build; `VCPKGRS_TRIPLET` and `VCPKGRS_DYNAMIC` change it.
  pkg-config is asked when vcpkg has no Tesseract (#75).
- `TESSERACT_RS_TESSDATA_LANGUAGES` sets the languages the bundled build
  downloads, and `TESSERACT_RS_TESSDATA_VARIANT` the models: `best`, `fast`
  or `standard`. Each variant has its own directory in the cache, and
  `default_tessdata_dir()` returns the one the crate was built with (#76).
- Everything the build downloads is verified. Traineddata comes from a fixed
  commit of its repository and has to match a SHA-256 listed in the crate.
  The Leptonica and Tesseract sources are checked by a SHA-256 over the paths
  and contents of the files in the archive. Sources and traineddata that are
  already on disk are used as they are (#76).
- A download that fails at one location is tried at a second one.
  `TESSERACT_RS_MIRROR` names a mirror that is tried first;
  `scripts/fill-mirror.sh` fills one (#76).
- The features `bundled` and `download`. `bundled` compiles the bundled
  sources, `download` lets the build fetch what is missing, and
  `build-tesseract`, still the default, is both. With `bundled` alone the
  HTTP client is not compiled, and the sources and traineddata have to be on
  disk (#76).

### Changed
- `use-system-tesseract` no longer enables `build-tesseract`. With
  `default-features = false` CMake, zip and the HTTP client are not compiled
  (#76).
- A language that the traineddata repository does not have stops the build
  before anything is downloaded (#76).
- `TESSERACT_EMBED_LANGUAGES` falls back to the languages in
  `TESSERACT_RS_TESSDATA_LANGUAGES` (#76).
- The dependency on `libc` is removed. It was not used (#76).
- The published crate no longer contains the repository's CI, hook and cargo
  configuration (#85).

### Fixed
- A source directory in the cache was used again after the bundled version
  had changed under the same crate version. The build records what it
  unpacked and fetches the sources again when that is not the pinned version
  (#76).

## [0.5.2] - 2026-12-01

### Security
- The bundled Tesseract is 5.5.5 instead of 5.5.2. Upstream fixed 28 security
  advisories in 5.5.3, 5.5.4 and 5.5.5, most of them crashes, out-of-bounds
  reads and endless loops on crafted images or traineddata files (#71).
- `PageIterator::paragraph_info()` wrote past two variables on its stack.
  Tesseract writes the two flags as 4-byte integers, and the function passed
  pointers to 1-byte booleans (#80).

### Changed
- Recognition results can differ from 0.5.1 on some inputs. The layout
  analysis of Tesseract 5.5.5 finds more text, for example small words
  between lines of large text and text at the edge of the image (#71).
- Dependencies are updated: cc 1.12.0, reqwest 0.13.5, thiserror 2.0.21 and
  pkg-config 0.3.34 (#72).

### Fixed
- On FreeBSD `init()` could fail with `InitError` at random when several
  threads called it at the same time. FreeBSD's libthr can hand the same
  `FILE` to two threads whose first `fopen()` calls coincide, and Tesseract
  reads traineddata with `fopen()`. `TesseractAPI::new()` now opens and
  closes a file once per process before Tesseract does (#84).
- `PageIterator::orientation()` and `PageIterator::paragraph_info()` could
  return `InvalidParameterError` at random. The C functions return nothing,
  and the bindings read a return value. Both return `Ok` now (#80).
- `PageIterator::paragraph_info()` returned two flags that Tesseract had not
  set when there is no paragraph model. This affects `use-system-tesseract`
  with a Tesseract older than 5.5.5, which leaves them uninitialised. They
  are `false` now in that case (#81).
- `ResultIterator::word_font_attributes()` tested half of a pointer to decide
  whether there is font information. The declaration now matches the C API,
  as does that of the function behind `get_text_direction()` (#80).
- The doc examples of `init_embedded()` and `embedded_languages()` did not
  compile: they applied `?` to `TesseractAPI::new()`, which does not return
  a `Result` (#74).

## [0.5.1] - 2026-11-30

### Fixed
- A download that failed on a network error, a timeout or a server error
  stopped the build at once. Downloads are now tried up to four times, 2, 4
  and 8 seconds apart. Answers that will not change, such as 404, still fail
  immediately. When every attempt fails, the message names the settings for
  building without network access (#68).

## [0.5.0] - 2026-11-30

### BREAKING CHANGES
- The bundled build no longer picks the C++ compiler itself. The compiler and
  its flags come from the `cc` crate, as they do for the C sources, and the
  C++ runtime to link follows the target. musl targets and builds with
  `CC=clang` on Linux therefore link libstdc++ instead of libc++. To keep the
  old behaviour set `CXX=clang++`, `CXXFLAGS=-stdlib=libc++` and
  `CXXSTDLIB=c++` (#45).

### Added
- `TESSERACT_RS_CACHE_DIR` sets the directory for the downloaded sources, the
  compiled libraries and tessdata. It has to be an absolute path (#49).
- `default_tessdata_dir()` returns the directory the bundled build downloads
  traineddata into, or `None` when it cannot be determined. It follows
  `TESSERACT_RS_CACHE_DIR`, and replaces the helper the README asked users to
  copy (#46).
- `TESSERACT_RS_SKIP_TESSDATA=1` keeps the build from downloading traineddata.
  Files that are already in the tessdata directory are still used, so
  `embed-tessdata` works with languages placed there beforehand (#47).
- `TESSERACT_RS_LEPTONICA_SRC` and `TESSERACT_RS_TESSERACT_SRC` take the
  absolute path of a source directory or zip archive. When they are set the
  build downloads no sources (#48).
- `CXXSTDLIB` chooses the C++ runtime library to link, for example `stdc++`
  or `c++` (#45).

### Changed
- `CXX`, `CXXFLAGS` and the toolchain configured for the target are used for
  the C++ build. They had no effect before (#45).
- `MACOSX_DEPLOYMENT_TARGET` is taken into account. The C++ build was pinned
  to macOS 10.15 before. A value below 10.15 still gets 10.15, with a build
  warning, because Tesseract needs `std::filesystem` (#51).

### Fixed
- The build panicked when there was no home directory or it could not be
  written to, as in Nix builds. It now keeps the cache in cargo's `OUT_DIR`
  and prints a warning (#49).
- Cross-compiling the bundled libraries did not work, because the flags for
  the target never reached the C++ build and platform decisions were made for
  the host. CI now cross-compiles to `aarch64-unknown-linux-gnu` (#45).
- Alpine needed clang and libc++ installed only for this crate. The bundled
  build now works with the distribution's own g++ and libstdc++ (#45).

## [0.4.3] - 2026-11-29

### Fixed
- The bundled Tesseract was compiled with a fallback tessdata directory of
  `<cache dir>/tessdata/tessdata/`. That directory never exists, and the
  absolute path of the build machine's home directory ended up in every binary
  that links the library. No fallback directory is compiled in any more. Pass
  the tessdata directory to `init()` or set `TESSDATA_PREFIX` when the program
  runs, as before (#50).
- On Windows a rebuild could keep and cache a stale `tesseract.lib` or
  `leptonica.lib`, because that name was found before the versioned file CMake
  had just written (#56).
- When the cached library could not be copied into the build directory, the
  fallback ran CMake but did not locate, install or cache the result. It now
  takes the same path as a build without a cache (#56).
- If that copy is blocked, for example by security software, and the library
  already in the build directory is identical to the cached one, it is used as
  it is instead of being rebuilt into the same blocked location (#52).
- The documentation did not build on docs.rs, because the docs.rs settings
  named a feature that no longer exists. It has been failing since at least
  0.2.0 (#60).

### Changed
- Leptonica and Tesseract are compiled from the sources as downloaded. The
  build script no longer edits them. Leptonica's console output stays switched
  off (#57).
- The README lists the Tesseract diagnostic options whose images have no
  captions in bundled builds (#57).

### Contributors
- Fixes by [@Waquo](https://github.com/Waquo) (#56, #57) and
  [@Phil-Fan](https://github.com/Phil-Fan) (#52).

## [0.4.2] - 2026-11-26

### Fixed
- The bundled build failed on Fedora, RHEL, AlmaLinux (including the
  manylinux_2_28 images) and other distributions where CMake installs into
  `lib64`. Leptonica 1.87.0 and Tesseract 5.5.2 put their libraries there,
  while the build script looks in `lib`, so linking stopped with
  "could not find native static library `leptonica`". The install directory
  is now pinned to `lib`. Versions 0.3.0 to 0.4.1 are affected.

## [0.4.1] - 2026-11-26

### Security
- Raised the `zip` build-dependency to 9.x (minimum 9.0.5). `zip` 8.x is in the
  affected range of several advisories, and GHSA-m665-v7pm-7grj is only fixed
  in 9.0.5 (#39). zip 9.8 and later need Rust 1.89; on Rust 1.88 pin an older
  9.x with `cargo update -p zip --precise 9.7.3`.

### Fixed
- `embed-tessdata` only ever downloaded `eng` and `tur`, so any other language
  in `TESSERACT_EMBED_LANGUAGES` was left out of the binary with nothing more
  than a build warning. Every listed language is now downloaded when it is
  missing, and a language that cannot be found fails the build (#37).
- Changing `TESSERACT_EMBED_LANGUAGES` now takes effect without a clean build.
- Tessdata downloads check the HTTP status and are written atomically, so a
  failed or interrupted download no longer leaves a broken `.traineddata`
  behind.
- On MSVC the bundled libraries now follow the `crt-static` target feature
  (`/MT` or `/MD`) instead of always using the dynamic C runtime (#35).
- The shared build cache was keyed on the library file name only, so libraries
  built for another crate version, target or C runtime could be reused. Build
  output now lives in `build/<crate version>/<target>/` inside the cache
  directory (#35).
- `CARGO_CLEAN=1` had no effect unless the build script happened to rerun for
  another reason. It now reliably rebuilds the libraries for the current
  target.

### Changed
- With the Visual Studio CMake generator the bundled libraries are always built
  in the Release configuration, as on every other platform. Debug cargo
  profiles previously built them unoptimized and against the debug C runtime.
- The `cache/`, `leptonica/`, `tesseract/` and `third_party/` directories at the
  top level of the cache directory are no longer used. They can be deleted
  unless an older version of this crate is still built on the same machine.

### Contributors
- Reported by [@logan-markewich](https://github.com/logan-markewich) and
  [@Phil-Fan](https://github.com/Phil-Fan) (#39),
  [@w-charlton-virifides](https://github.com/w-charlton-virifides) (#37) and
  [@Waquo](https://github.com/Waquo) (#35).

## [0.4.0] - 2026-07-31

### Added
- `use-system-tesseract` feature: link against a system-installed Tesseract
  (Homebrew, `libtesseract-dev`, ...) via pkg-config instead of compiling the
  bundled sources — builds go from minutes to seconds.
- `tesseract-rs-cli` — a new command-line OCR tool (`tesseract-rs <image>`),
  shipped as a workspace crate. Install via `cargo install tesseract-rs-cli`
  (bundled Tesseract) or `cargo install tesseract-rs-cli --no-default-features
  --features use-system-tesseract` (system Tesseract).

### Fixed
- `process_pages()` crashed with SIGSEGV on tesseract 5.5.3: the FFI
  signature of `TessBaseAPIProcessPages` declared a `char *` return type,
  but the C API returns `BOOL`. On success the value `1` was treated as a
  pointer and dereferenced. The signature now returns `c_int` and the text
  is fetched via `GetUTF8Text`.

## [0.3.1] - 2026-07-31

### Fixed
- Fixed the macOS build failing on Xcode 26+ runners: `std::filesystem` was
  reported unavailable (introduced in macOS 10.15) because no deployment
  target was set and the runner's default dropped below 10.15. The build now
  pins `CMAKE_OSX_DEPLOYMENT_TARGET` / `-mmacosx-version-min` to 10.15 (#32).

### Contributors
- Reported by [@pndaza](https://github.com/pndaza) (#32).

## [0.3.0] - 2026-07-08

### BREAKING CHANGES
- Raised the minimum supported Rust version (MSRV) to **1.88** (required by the
  upgraded dependencies).
- `get_int_variable()`, `get_bool_variable()` and `get_double_variable()` now
  return the actual variable value and `Err(GetVariableError)` when the
  variable is not found, instead of the C `BOOL` success flag.

### Added
- FreeBSD support — the build and full test suite now run on FreeBSD in CI
  (via a FreeBSD VM).
- `embed-tessdata` feature: embed `.traineddata` directly into the compiled
  binary and load it at runtime with `init_embedded()` / `embedded_languages()`.

### Changed
- Upgraded the bundled Tesseract **5.3.4 → 5.5.2** and Leptonica
  **1.84.1 → 1.87.0**, now compiled with C++17.
- Upgraded all dependencies to their latest versions (thiserror 2, reqwest
  0.13, zip 7 deflate-only, imageproc 0.27, etc.).

### Fixed
- Fixed a SIGSEGV caused by truncated `TessBaseAPIInit4` / `TessBaseAPIInit5`
  FFI signatures (missing trailing parameters).
- Fixed the `TessBaseAPIGet{Int,Bool,Double}Variable` FFI signatures (missing
  output pointer), which returned wrong values and could corrupt memory.
- Fixed the Windows debug build failing to locate the `d`-suffixed static
  libraries (#17).

### Contributors
- FreeBSD support and the `embed-tessdata` feature were contributed by
  [@mwstowe](https://github.com/mwstowe) (#20).
- The deflate-only `zip` configuration was contributed by
  [@YageGeng](https://github.com/YageGeng) (#25).
- The Windows debug-library and C++17 build fixes were cross-checked against
  the maintained [xberg-tesseract](https://github.com/xberg-io/xberg) fork.

## [0.2.0] - 2026-03-23

### BREAKING CHANGES
- Removed `Clone` impl for `TesseractAPI` — use `try_clone()` instead
- Removed `MutableIterator` type from public API
- Removed duplicate `analyze_layout()` — use `analyse_layout()` (matches C API)
- Removed `get_mutable_iterator()` — use `get_iterator()`
- Changed `is_valid_word()` return type from `Result<i32>` to `Result<bool>`
- Changed `PageIterator` methods to return `Result<T>` instead of bare types
- Changed `TessMonitor` methods to return `Result<T>` instead of bare types
- Changed `TessResultRenderer` methods to return `Result<T>` instead of bare types
- Removed duplicate `MutexError` variant — use `MutexLockError`
- Deprecated `get_word_confidences()` — use `all_word_confidences()`

### Fixed
- **Critical:** Use-after-free in `process_pages()` CString handling
- **Critical:** Undefined behavior in `detect_os()` freeing Tesseract's static pointer
- **Critical:** Unsafe `transmute` replaced with safe `from_int()` enum conversions
- **Critical:** Memory leak in `get_word_confidences()` (never called `TessDeleteIntArray`)
- **Critical:** `ChoiceIterator` incorrectly freed internal Tesseract pointer via `TessDeleteText`
- Fixed `print_variables_to_file()` inverted success/error logic
- Fixed `get_unichar()` panicking on mutex lock failure
- Fixed inconsistent mutex error handling (some modules panicked, others returned errors)
- Fixed `Drop` implementations to use `if let Ok()` pattern (no panic on poisoned mutex)
- Fixed null pointer comparison using `==` instead of `.is_null()`

### Added
- `TesseractAPI::try_clone()` — fallible clone that returns `Result`
- `ResultIterator::get_choice_iterator()` — access alternative recognition choices
- Re-exported `TessOrientation`, `TessWritingDirection`, `TessTextlineOrder`, `TessParagraphJustification`
- Consistent `#[cfg(feature = "build-tesseract")]` on all extern blocks
- 179 tests (from 14) covering all modules with 91.6% coverage
- End-to-end tests simulating real-world usage scenarios
- Shared test helpers module

### Removed
- `src/mutable_iterator.rs` — was a complete duplicate of `ResultIterator`
- Unnecessary clippy allow attributes

## [0.1.20] - 2025-07-27

### Added
- Comprehensive unit tests for error handling and enums
- Benchmark tests using criterion
- Code coverage reporting with tarpaulin
- Commit message standards (Conventional Commits) 
- Pre-commit hooks with Husky for code quality
- CI/CD pipeline with clippy, rustfmt, and security audit
- Contributing guidelines

### Fixed
- Windows build issues with environment variables
- CMake policy version compatibility
- Windows library detection with multiple possible library names
- FFI binding issues by enabling legacy engine support
- Git's link.exe conflict on Windows CI
- All clippy warnings

### Changed
- Improved build script with better error handling
- Enhanced Windows support with fallback mechanisms
- Updated dependencies to latest versions

## [0.1.19] - Previous releases

- Initial release with basic Tesseract OCR bindings
- Optional built-in compilation support
- Cross-platform support (Windows, macOS, Linux)