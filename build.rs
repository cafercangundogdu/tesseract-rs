#![allow(clippy::uninlined_format_args)]
// When both `bundled` and `use-system-tesseract` are enabled, the
// bundled-build module is compiled (it hosts shared helpers) but its build
// entry point is not called — silence the resulting dead-code warnings.
#![cfg_attr(
    all(feature = "bundled", feature = "use-system-tesseract"),
    allow(dead_code)
)]

// Shared with the library, which uses it for `default_tessdata_dir()`.
#[cfg(feature = "bundled")]
#[path = "src/cache_dir.rs"]
mod cache_dir;

// Generated, with one line per file. rustfmt would spread each over four.
#[cfg(all(feature = "bundled", feature = "download"))]
#[rustfmt::skip]
#[path = "build/tessdata_checksums.rs"]
mod tessdata_checksums;

/// A `CARGO_CFG_TARGET_*` value, for example `target_cfg("OS")`. These
/// describe the target, whereas `cfg!` in a build script describes the
/// machine the script runs on.
#[cfg(any(feature = "bundled", feature = "use-system-tesseract"))]
fn target_cfg(name: &str) -> String {
    std::env::var(format!("CARGO_CFG_TARGET_{}", name)).unwrap_or_default()
}

/// Link the C++ runtime that Tesseract needs.
///
/// Follows the `cc` crate: `CXXSTDLIB_<target>` or `CXXSTDLIB` names the
/// library, and an empty value links none. Without them it is libc++ on
/// Apple platforms, FreeBSD and OpenBSD, the shared libc++ of the NDK on
/// Android, nothing on MSVC and libstdc++ everywhere else.
#[cfg(any(feature = "bundled", feature = "use-system-tesseract"))]
fn link_cxx_runtime() {
    let target = std::env::var("TARGET").unwrap_or_default();
    let vars = [
        format!("CXXSTDLIB_{}", target),
        format!("CXXSTDLIB_{}", target.replace('-', "_")),
        "CXXSTDLIB".to_string(),
    ];
    for var in &vars {
        println!("cargo:rerun-if-env-changed={}", var);
    }

    let runtime = vars
        .iter()
        .find_map(|var| std::env::var(var).ok())
        .unwrap_or_else(|| {
            let os = target_cfg("OS");
            if target_cfg("ENV") == "msvc" {
                String::new()
            } else if target_cfg("VENDOR") == "apple" || os == "freebsd" || os == "openbsd" {
                "c++".to_string()
            } else if os == "android" {
                // What the cc crate links for other C++ code in the same
                // library, and the runtime that is safe when an app has more
                // than one native library. The app has to ship
                // libc++_shared.so.
                "c++_shared".to_string()
            } else {
                "stdc++".to_string()
            }
        });
    if !runtime.is_empty() {
        println!("cargo:rustc-link-lib={}", runtime);
    }
    // The NDK keeps the ABI library out of libc++_static.a. clang++ adds it
    // when it links, rustc does not.
    if runtime == "c++_static" {
        println!("cargo:rustc-link-lib=c++abi");
    }
}

/// Print the link directives for the shim, the C++ wrappers that keep
/// exceptions from reaching Rust.
///
/// The shim calls into libtesseract, and linkers that read static libraries
/// once need it in front. So this runs before anything prints the directives
/// for Tesseract. `build_shim()` compiles the library later, when the
/// Tesseract headers have been built or found.
#[cfg(any(feature = "bundled", feature = "use-system-tesseract"))]
fn link_shim() {
    let out_dir = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR not set"));
    println!("cargo:rustc-link-lib=static=tesseract_rs_shim");
    println!("cargo:rustc-link-search=native={}", out_dir.display());
}

/// Compile `src/shim.cpp`, the wrappers, and `src/shim_throw.cpp`, which
/// the tests use.
///
/// `include_dirs` is where `tesseract/capi.h` is looked for. The compiler
/// and its flags for the target come from the `cc` crate, which is also
/// where the `cmake` crate gets them for Tesseract, so `CXX`, `CXXFLAGS`,
/// the C runtime chosen by `crt-static` and cross toolchains apply to both.
/// `cxx_flags` are added to them, in the form they are given to CMake.
#[cfg(any(feature = "bundled", feature = "use-system-tesseract"))]
fn build_shim(include_dirs: &[std::path::PathBuf], cxx_flags: &[String]) {
    println!("cargo:rerun-if-changed=src/shim.cpp");
    println!("cargo:rerun-if-changed=src/shim_throw.cpp");

    let mut shim = cc::Build::new();
    shim.cpp(true)
        .file("src/shim.cpp")
        .file("src/shim_throw.cpp")
        .includes(include_dirs)
        // Tesseract is built optimised whatever the cargo profile is. The
        // wrappers sit on every call into it.
        .opt_level(2)
        // The headers are not ours, and cc turns compiler warnings into
        // cargo warnings.
        .warnings(false)
        // link_shim() has printed the directives for the library, and
        // link_cxx_runtime() names the C++ runtime, after the libraries
        // that need it.
        .cargo_metadata(false);
    // The C API functions are declared extern "C". With /EHsc, which
    // Tesseract is built with, MSVC takes that as a promise that they do
    // not throw and leaves out the handlers around the calls. /EHs makes no
    // such assumption.
    let msvc = target_cfg("ENV") == "msvc";
    for flag in cxx_flags {
        if msvc && flag.starts_with("/EH") {
            continue;
        }
        // The flags are written for CMake's command line, where quotes keep
        // a path with spaces together. Here every flag is one argument.
        shim.flag(flag.replace('"', ""));
    }
    if msvc {
        shim.flag("/EHs");
        // cc puts CXXFLAGS behind the flags given here, and a /EHsc in them
        // would bring the assumption back. cl reads _CL_ after its command
        // line, so /EHc- there has the last word.
        let mut last_options = std::env::var("_CL_").unwrap_or_default();
        last_options.push_str(" /EHc-");
        shim.env("_CL_", last_options);
    }
    shim.compile("tesseract_rs_shim");
}

/// The traineddata models the build downloads, selected with
/// `TESSERACT_RS_TESSDATA_VARIANT`.
#[derive(Clone, Copy)]
enum TessdataVariant {
    Best,
    Fast,
    Standard,
}

impl TessdataVariant {
    /// The repository of github.com/tesseract-ocr that holds the files.
    #[cfg(all(feature = "bundled", feature = "download"))]
    fn repository(self) -> &'static str {
        match self {
            TessdataVariant::Best => "tessdata_best",
            TessdataVariant::Fast => "tessdata_fast",
            TessdataVariant::Standard => "tessdata",
        }
    }

    /// The commit the repository is pinned to, and the SHA-256 of every
    /// `<lang>.traineddata` at its top level in that commit.
    #[cfg(all(feature = "bundled", feature = "download"))]
    fn pinned(self) -> (&'static str, &'static [(&'static str, &'static str)]) {
        use tessdata_checksums::*;
        match self {
            TessdataVariant::Best => (TESSDATA_BEST_COMMIT, TESSDATA_BEST_SHA256),
            TessdataVariant::Fast => (TESSDATA_FAST_COMMIT, TESSDATA_FAST_SHA256),
            TessdataVariant::Standard => (TESSDATA_COMMIT, TESSDATA_SHA256),
        }
    }

    /// Name of the directory inside the cache directory. Every variant has
    /// its own: the directory is shared between projects and a file that
    /// exists is not downloaded again, so a common one would hand the models
    /// of one variant to a build that asked for another. `best` keeps the
    /// name the directory had before there was a choice.
    fn dir_name(self) -> &'static str {
        match self {
            TessdataVariant::Best => "tessdata",
            TessdataVariant::Fast => "tessdata_fast",
            TessdataVariant::Standard => "tessdata_standard",
        }
    }
}

/// The variant named by `TESSERACT_RS_TESSDATA_VARIANT`, `best` when the
/// variable is unset or empty.
fn tessdata_variant() -> TessdataVariant {
    static VARIANT: std::sync::OnceLock<TessdataVariant> = std::sync::OnceLock::new();
    *VARIANT.get_or_init(|| {
        const VAR: &str = "TESSERACT_RS_TESSDATA_VARIANT";
        println!("cargo:rerun-if-env-changed={}", VAR);
        let value = std::env::var(VAR).unwrap_or_default();
        match value.trim() {
            "" | "best" => TessdataVariant::Best,
            "fast" => TessdataVariant::Fast,
            "standard" => TessdataVariant::Standard,
            other => panic!(
                "{} is {:?}, expected one of best, fast, standard",
                VAR, other
            ),
        }
    })
}

#[cfg(feature = "bundled")]
mod build_tesseract {
    use crate::cache_dir::{env_path, user_cache_dir, CACHE_DIR_VAR};
    use crate::{link_cxx_runtime, target_cfg, tessdata_variant};
    use cmake::Config;
    #[cfg(feature = "download")]
    use sha2::{Digest, Sha256};
    use std::env;
    use std::fs;
    #[cfg(feature = "download")]
    use std::io::Read;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::OnceLock;
    #[cfg(feature = "download")]
    use std::time::Duration;

    // The sources the bundled build compiles: the version, the digest of its
    // source tree (see tree_digest()) and the GitHub repository whose tag of
    // that version is downloaded. To move to another version, change it here,
    // run scripts/source-digest.py and paste the digest it prints.
    // NOTE: when bumping these, also update the Windows library name variants
    // in build_or_use_cached() (leptonica-<ver>.lib and tesseract<MAJ><MIN>.lib).
    const LEPTONICA_VERSION: &str = "1.87.0";
    const LEPTONICA_SHA256: &str =
        "ae7558c0d0d58721ee4298e1c199afa87d2da70367f85ff9ae8c0f1caa21778d";
    const LEPTONICA_REPOSITORY: &str = "DanBloomberg/leptonica";

    const TESSERACT_VERSION: &str = "5.5.5";
    const TESSERACT_SHA256: &str =
        "7834590d1c5b59e43a24a966aa0cb761940035b2fd62128e204cdf7551df0631";
    const TESSERACT_REPOSITORY: &str = "tesseract-ocr/tesseract";

    /// A library that is compiled from sources. The repository is only read
    /// by a build that can download.
    #[cfg_attr(not(feature = "download"), allow(dead_code))]
    struct Source {
        name: &'static str,
        version: &'static str,
        sha256: &'static str,
        repository: &'static str,
        src_var: &'static str,
    }

    const LEPTONICA: Source = Source {
        name: "leptonica",
        version: LEPTONICA_VERSION,
        sha256: LEPTONICA_SHA256,
        repository: LEPTONICA_REPOSITORY,
        src_var: LEPTONICA_SRC_VAR,
    };
    const TESSERACT: Source = Source {
        name: "tesseract",
        version: TESSERACT_VERSION,
        sha256: TESSERACT_SHA256,
        repository: TESSERACT_REPOSITORY,
        src_var: TESSERACT_SRC_VAR,
    };

    #[cfg(feature = "download")]
    impl Source {
        /// Where the archive is downloaded from, in the order to try. Every
        /// download is checked against the pinned digest, so it does not
        /// matter which location delivers it.
        fn locations(&self) -> Vec<String> {
            let mut urls = Vec::new();
            if let Some(mirror) = mirror() {
                urls.push(format!("{}/{}-{}.zip", mirror, self.name, self.version));
            }
            // The archive GitHub generates for the tag of the version.
            urls.push(format!(
                "https://github.com/{}/archive/refs/tags/{}.zip",
                self.repository, self.version
            ));
            // The host the URL above redirects to, with the same file. It
            // is asked directly when github.com does not answer.
            urls.push(format!(
                "https://codeload.github.com/{}/zip/refs/tags/{}",
                self.repository, self.version
            ));
            urls
        }
    }

    /// Where a traineddata file of the selected variant is downloaded from,
    /// in the order to try.
    #[cfg(feature = "download")]
    fn tessdata_locations(filename: &str) -> Vec<String> {
        let repository = tessdata_variant().repository();
        let (commit, _) = tessdata_variant().pinned();
        let mut urls = Vec::new();
        if let Some(mirror) = mirror() {
            urls.push(format!("{}/{}/{}", mirror, repository, filename));
        }
        // The host that github.com/<repository>/raw/ redirects to. The
        // redirect is left out: it has failed while this host answered.
        urls.push(format!(
            "https://raw.githubusercontent.com/tesseract-ocr/{}/{}/{}",
            repository, commit, filename
        ));
        // jsDelivr keeps its own copy of the files of a commit. It serves
        // nothing above 20 MB, which leaves out seven models of the standard
        // variant, eng among them.
        urls.push(format!(
            "https://cdn.jsdelivr.net/gh/tesseract-ocr/{}@{}/{}",
            repository, commit, filename
        ));
        urls
    }

    /// The base URL in `TESSERACT_RS_MIRROR`, without a slash at the end.
    /// Downloads are tried there first:
    ///
    /// ```text
    /// <base>/leptonica-<version>.zip
    /// <base>/tesseract-<version>.zip
    /// <base>/<tessdata_best, tessdata_fast or tessdata>/<lang>.traineddata
    /// ```
    #[cfg(feature = "download")]
    fn mirror() -> Option<String> {
        static MIRROR: OnceLock<Option<String>> = OnceLock::new();
        MIRROR
            .get_or_init(|| {
                const VAR: &str = "TESSERACT_RS_MIRROR";
                println!("cargo:rerun-if-env-changed={}", VAR);
                let value = env::var(VAR).unwrap_or_default();
                let base = value.trim().trim_end_matches('/');
                if base.is_empty() {
                    return None;
                }
                if !base.starts_with("https://") && !base.starts_with("http://") {
                    panic!("{} must be an http or https URL, got {}", VAR, base);
                }
                Some(base.to_string())
            })
            .clone()
    }

    /// Variables that point the build at sources that are already on disk,
    /// so that nothing is downloaded.
    const LEPTONICA_SRC_VAR: &str = "TESSERACT_RS_LEPTONICA_SRC";
    const TESSERACT_SRC_VAR: &str = "TESSERACT_RS_TESSERACT_SRC";

    /// Languages a bundled build downloads when
    /// `TESSERACT_RS_TESSDATA_LANGUAGES` names none.
    const DEFAULT_LANGUAGES: &[&str] = &["eng", "tur"];
    const TESSDATA_LANGUAGES_VAR: &str = "TESSERACT_RS_TESSDATA_LANGUAGES";

    /// Where the bundled build keeps what it reuses between runs: the
    /// downloaded sources, the compiled libraries and tessdata.
    ///
    /// `TESSERACT_RS_CACHE_DIR` sets it explicitly. Otherwise it is a per-user
    /// directory. When that cannot be determined or created, as in a sandbox
    /// without a writable home directory, everything stays in `OUT_DIR`.
    pub fn get_custom_out_dir() -> PathBuf {
        static DIR: OnceLock<PathBuf> = OnceLock::new();
        DIR.get_or_init(resolve_cache_dir).clone()
    }

    fn resolve_cache_dir() -> PathBuf {
        println!("cargo:rerun-if-env-changed={}", CACHE_DIR_VAR);
        if let Some(dir) = env_path(CACHE_DIR_VAR) {
            // The build script runs in the package directory, which for a
            // dependency is inside cargo's registry. A relative path would
            // end up there.
            if !dir.is_absolute() {
                panic!(
                    "{} must be an absolute path, got {}",
                    CACHE_DIR_VAR,
                    dir.display()
                );
            }
            fs::create_dir_all(&dir).unwrap_or_else(|e| {
                panic!(
                    "Failed to create {} {}: {}",
                    CACHE_DIR_VAR,
                    dir.display(),
                    e
                )
            });
            return dir;
        }

        if let Some(dir) = user_cache_dir() {
            match fs::create_dir_all(&dir) {
                Ok(()) => return dir,
                Err(e) => println!("cargo:warning=Cannot create {}: {}", dir.display(), e),
            }
        }

        let dir =
            PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR not set")).join("tesseract-rs");
        fs::create_dir_all(&dir)
            .unwrap_or_else(|e| panic!("Failed to create {}: {}", dir.display(), e));
        println!(
            "cargo:warning=No usable per-user directory, keeping the build cache in {}. \
             Set {} to choose a location.",
            dir.display(),
            CACHE_DIR_VAR
        );
        dir
    }

    pub fn build() {
        let static_gomp = cfg!(feature = "gomp-static").then(find_static_gomp);
        let custom_out_dir = get_custom_out_dir();

        println!("cargo:warning=custom_out_dir: {:?}", custom_out_dir);

        // Everything compiled here depends on the crate version (bundled
        // library versions and build flags), on the target and,
        // for MSVC, on the C runtime. Each combination gets its own directory
        // so that it is not handed libraries built for another one. Compiler
        // settings taken from the environment (CC, CFLAGS, ...) are not part
        // of the key; CARGO_CLEAN forces a rebuild after changing those.
        // Only tessdata stays at the top level, where it is shared.
        let version_dir = custom_out_dir.join("build").join(env!("CARGO_PKG_VERSION"));

        // Libraries built from sources the user supplied are kept apart from
        // the ones built from the bundled versions.
        let leptonica_src = supplied_source(LEPTONICA.src_var);
        let tesseract_src = supplied_source(TESSERACT.src_var);
        let mut target_dir = target_dir_name();
        if leptonica_src.is_some() || tesseract_src.is_some() {
            target_dir.push_str("-custom-src");
        }
        let out_dir = version_dir.join(target_dir);

        // Without this cargo would not rerun the build script when the
        // variable is set, and the clean request would be ignored.
        println!("cargo:rerun-if-env-changed=CARGO_CLEAN");
        if env::var("CARGO_CLEAN").is_ok() {
            clean_build_dir(&out_dir);
        }

        let cache_dir = out_dir.join("cache");
        std::fs::create_dir_all(&cache_dir).expect("Failed to create cache directory");

        let third_party_dir = version_dir.join("third_party");

        let cargo_out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR not set"));

        let leptonica_dir = source_dir(
            &LEPTONICA,
            leptonica_src.as_deref(),
            &third_party_dir,
            &cargo_out_dir,
        );
        let tesseract_dir = source_dir(
            &TESSERACT,
            tesseract_src.as_deref(),
            &third_party_dir,
            &cargo_out_dir,
        );

        // CMake keeps the results of its platform checks in the build
        // directory. On Android they depend on the API level: fmemopen() is
        // there from 23 on. A build for another level must not find them.
        let cmake_out_dir = match android() {
            Some(android) => cargo_out_dir.join(format!("android-{}", android.api_level)),
            None => cargo_out_dir.clone(),
        };

        let (cxx_flags, additional_defines) = get_os_specific_config();

        let leptonica_install_dir = out_dir.join("leptonica");
        let leptonica_cache_dir = cache_dir.join("leptonica");

        build_or_use_cached(
            "leptonica",
            &leptonica_cache_dir,
            &leptonica_install_dir,
            None,
            || {
                let mut leptonica_config = Config::new(&leptonica_dir);
                leptonica_config.out_dir(cmake_out_dir.join("leptonica"));
                // Preserve the console suppression previously injected into environ.h.
                leptonica_config.cflag("-DNO_CONSOLE_IO");
                if android().is_some() {
                    leptonica_config.cflag(ANDROID_NO_DEBUG_INFO);
                }

                select_generator(&mut leptonica_config);

                // Only use sccache if not in CI
                if env::var("CI").is_err()
                    && env::var("RUSTC_WRAPPER").unwrap_or_default() == "sccache"
                {
                    leptonica_config
                        .env("CC", "sccache cc")
                        .env("CXX", "sccache c++");
                }
                leptonica_config
                    // `profile` also selects the configuration built by
                    // multi-config generators (Visual Studio), which would
                    // otherwise follow the cargo profile.
                    .profile("Release")
                    .define("CMAKE_POLICY_VERSION_MINIMUM", "3.5")
                    .define("CMAKE_BUILD_TYPE", "Release")
                    .define("BUILD_PROG", "OFF")
                    .define("BUILD_SHARED_LIBS", "OFF")
                    .define("ENABLE_ZLIB", "OFF")
                    .define("ENABLE_PNG", "OFF")
                    .define("ENABLE_JPEG", "OFF")
                    .define("ENABLE_TIFF", "OFF")
                    .define("ENABLE_WEBP", "OFF")
                    .define("ENABLE_OPENJPEG", "OFF")
                    .define("ENABLE_GIF", "OFF")
                    .define("SW_BUILD", "OFF")
                    .define("HAVE_LIBZ", "0")
                    .define("ENABLE_LTO", "OFF")
                    .define("CMAKE_INSTALL_PREFIX", &leptonica_install_dir);

                for flag in &cxx_flags {
                    leptonica_config.cxxflag(flag);
                }
                for (key, value) in &additional_defines {
                    leptonica_config.define(key, value);
                }

                leptonica_config.build();
            },
        );

        let leptonica_include_dir = leptonica_install_dir.join("include");
        let leptonica_lib_dir = leptonica_install_dir.join("lib");
        let tesseract_build_dir = cmake_out_dir.join("tesseract");
        let tesseract_install_dir = out_dir.join("tesseract");
        let tesseract_cache_dir = cache_dir.join("tesseract");
        let tessdata_prefix = tessdata_dir();
        // Keep recognition images in memory without PNG encoding/decoding.
        // The bitmap fonts for diagnostic captions require TIFF support.
        let tesseract_cxx_flags = [
            "-DTESSERACT_IMAGEDATA_AS_PIX",
            "-DTESSERACT_DISABLE_DEBUG_FONTS",
        ];

        let cmake_cache = cfg!(feature = "openmp")
            .then_some(tesseract_build_dir.join("build").join("CMakeCache.txt"));
        let openmp_runtime_path = build_or_use_cached(
            "tesseract",
            &tesseract_cache_dir,
            &tesseract_install_dir,
            cmake_cache.as_deref(),
            || {
                let mut tesseract_config = Config::new(&tesseract_dir);
                tesseract_config.out_dir(&tesseract_build_dir);
                select_generator(&mut tesseract_config);

                // Only use sccache if not in CI
                if env::var("CI").is_err()
                    && env::var("RUSTC_WRAPPER").unwrap_or_default() == "sccache"
                {
                    tesseract_config
                        .env("CC", "sccache cc")
                        .env("CXX", "sccache c++");
                }
                tesseract_config
                    .profile("Release")
                    .define("CMAKE_POLICY_VERSION_MINIMUM", "3.5")
                    .define("CMAKE_BUILD_TYPE", "Release")
                    .define("BUILD_TRAINING_TOOLS", "OFF")
                    .define("BUILD_SHARED_LIBS", "OFF")
                    .define("DISABLE_ARCHIVE", "ON")
                    .define("DISABLE_CURL", "ON")
                    .define("DISABLE_OPENCL", "ON")
                    .define("Leptonica_DIR", &leptonica_install_dir)
                    .define("LEPTONICA_INCLUDE_DIR", &leptonica_include_dir)
                    .define("LEPTONICA_LIBRARY", &leptonica_lib_dir)
                    .define("CMAKE_PREFIX_PATH", &leptonica_install_dir)
                    .define("CMAKE_INSTALL_PREFIX", &tesseract_install_dir)
                    // TESSDATA_PREFIX is deliberately not defined. Tesseract
                    // would compile it in as a fallback data directory, which
                    // puts an absolute path of the build machine into every
                    // binary. Callers pass the data path to init() instead.
                    .define("DISABLE_TIFF", "ON")
                    .define("DISABLE_PNG", "ON")
                    .define("DISABLE_JPEG", "ON")
                    .define("DISABLE_WEBP", "ON")
                    .define("DISABLE_OPENJPEG", "ON")
                    .define("DISABLE_ZLIB", "ON")
                    .define("DISABLE_LIBXML2", "ON")
                    .define("DISABLE_LIBICU", "ON")
                    .define("DISABLE_LZMA", "ON")
                    .define("DISABLE_GIF", "ON")
                    .define("DISABLE_DEBUG_MESSAGES", "ON")
                    .define("debug_file", "/dev/null")
                    .define("HAVE_LIBARCHIVE", "OFF")
                    .define("HAVE_LIBCURL", "OFF")
                    .define("HAVE_TIFFIO_H", "OFF")
                    .define("GRAPHICS_DISABLED", "ON")
                    .define("DISABLED_LEGACY_ENGINE", "OFF")
                    .define("USE_OPENCL", "OFF")
                    .define(
                        "OPENMP_BUILD",
                        if cfg!(feature = "openmp") {
                            "ON"
                        } else {
                            "OFF"
                        },
                    )
                    .define("BUILD_TESTS", "OFF")
                    .define("ENABLE_LTO", "OFF")
                    .define("BUILD_PROG", "OFF")
                    .define("SW_BUILD", "OFF")
                    .define("LEPT_TIFF_RESULT", "FALSE")
                    .define("INSTALL_CONFIGS", "ON")
                    .define("USE_SYSTEM_ICU", "ON");

                if cfg!(feature = "openmp")
                    && env::var("TARGET").as_deref() == Ok("aarch64-pc-windows-msvc")
                {
                    // Upstream Tesseract adds this SIMD flag only on x86/x64.
                    // On ARM64, /openmp:llvm alone triggers MSVC C7660 on the
                    // omp simd pragma in dotproduct.cpp. Remove this once the
                    // minimum supported Tesseract version fixes its ARM64 flags.
                    tesseract_config.define("DOTPRODUCT_FLAGS", "-openmp:experimental");
                }

                for flag in &cxx_flags {
                    tesseract_config.cxxflag(flag);
                }
                for flag in tesseract_cxx_flags {
                    tesseract_config.cxxflag(flag);
                }
                for (key, value) in &additional_defines {
                    tesseract_config.define(key, value);
                }

                if android().is_some() {
                    // The NDK toolchain file lets find_package() search only
                    // below the NDK. Without this root Leptonica is found
                    // through pkg-config, if that is installed, or not at
                    // all.
                    tesseract_config
                        .define("CMAKE_FIND_ROOT_PATH", cmake_path(&leptonica_install_dir))
                        .define(
                            "CpuFeaturesNdkCompat_DIR",
                            cmake_path(&write_cpu_features_stub(&cargo_out_dir)),
                        );
                }

                tesseract_config.build();
            },
        );

        println!("cargo:rerun-if-changed=build.rs");

        build_bundled_shim(&tesseract_install_dir, &cxx_flags);
        emit_link_directives(&leptonica_install_dir, &tesseract_install_dir);
        if let Some(runtime_path) = openmp_runtime_path {
            let link_path = if let Some(archive) = &static_gomp {
                assert!(
                    library_link_name(&runtime_path).as_deref() == Some("gomp"),
                    "gomp-static requires GNU OpenMP, but Tesseract selected {}. If you changed compilers, rebuild with CARGO_CLEAN=1.",
                    runtime_path.display()
                );
                // Tesseract's OpenMP objects are the same for either link mode.
                // Only replace the runtime at the final Rust link.
                archive
            } else {
                &runtime_path
            };
            emit_openmp_link_directives(link_path);
        }

        println!(
            "cargo:warning=Leptonica include dir: {:?}",
            leptonica_include_dir
        );
        println!("cargo:warning=Leptonica lib dir: {:?}", leptonica_lib_dir);
        println!(
            "cargo:warning=Tesseract install dir: {:?}",
            tesseract_install_dir
        );
        println!("cargo:warning=Tessdata dir: {:?}", tessdata_prefix);

        download_tessdata(&tessdata_languages());
    }

    /// C++ flags and CMake definitions for the target.
    ///
    /// The flags are added to the ones the `cmake` crate takes from `cc`, so
    /// the compiler and the flags configured for the target (`CXX`,
    /// `CXXFLAGS`, cross toolchains) stay in effect. Defining
    /// `CMAKE_CXX_FLAGS` or `CMAKE_CXX_COMPILER` here would replace them.
    fn get_os_specific_config() -> (Vec<String>, Vec<(String, String)>) {
        let mut cxx_flags: Vec<String> = Vec::new();
        let mut additional_defines = Vec::new();

        if target_cfg("OS") == "macos" {
            cxx_flags.push("-stdlib=libc++".to_string());
            cxx_flags.push("-std=c++17".to_string());
            // cc derives -mmacosx-version-min from this variable, for C and
            // for C++. Without it Xcode 26+ runners end up below what
            // Tesseract needs (issue #32), so hand it the version we settled
            // on. CMAKE_OSX_DEPLOYMENT_TARGET is the cmake-level setting and
            // is kept consistent with it.
            let deployment_target = macos_deployment_target();
            env::set_var("MACOSX_DEPLOYMENT_TARGET", &deployment_target);
            additional_defines.push(("CMAKE_OSX_DEPLOYMENT_TARGET".to_string(), deployment_target));
        } else if target_cfg("ENV") == "msvc" {
            cxx_flags.extend(["/EHsc", "/MP", "/std:c++17"].map(String::from));
            if target_cfg("ARCH") == "aarch64" {
                cxx_flags.push(hide_arm_isa_macro());
            }
            // No /MD or /MT here: the runtime is selected through
            // CMAKE_MSVC_RUNTIME_LIBRARY below, and a flag in the per-config
            // variables would override it.
            additional_defines.push(("CMAKE_C_FLAGS_RELEASE".to_string(), "/O2".to_string()));
            additional_defines.push(("CMAKE_CXX_FLAGS_RELEASE".to_string(), "/O2".to_string()));
            additional_defines.push((
                "CMAKE_WINDOWS_EXPORT_ALL_SYMBOLS".to_string(),
                "ON".to_string(),
            ));
            // Link the same C runtime as the Rust code these libraries end up
            // in: static with `-C target-feature=+crt-static`, dynamic
            // otherwise. rustc always uses the release runtime, so there is
            // no debug variant to select.
            let runtime_library = if crt_static() {
                "MultiThreaded"
            } else {
                "MultiThreadedDLL"
            };
            additional_defines.push((
                "CMAKE_MSVC_RUNTIME_LIBRARY".to_string(),
                runtime_library.to_string(),
            ));
            // CMAKE_MSVC_RUNTIME_LIBRARY is ignored unless policy CMP0091 is
            // NEW. Tesseract enables it itself, but Leptonica's minimum CMake
            // version predates the policy, so opt in explicitly.
            additional_defines.push((
                "CMAKE_POLICY_DEFAULT_CMP0091".to_string(),
                "NEW".to_string(),
            ));
        } else {
            cxx_flags.push("-std=c++17".to_string());
        }

        if let Some(android) = android() {
            // With these two the cmake crate leaves the compiler to the
            // toolchain file and passes on only the flags from the
            // environment.
            if let Some(ndk) = &android.ndk {
                additional_defines.push((
                    "CMAKE_TOOLCHAIN_FILE".to_string(),
                    cmake_path(&ndk_toolchain_file(ndk)),
                ));
            }
            additional_defines.push(("ANDROID_ABI".to_string(), android_abi().to_string()));
            additional_defines.push((
                "ANDROID_PLATFORM".to_string(),
                format!("android-{}", android.api_level),
            ));
            cxx_flags.push(ANDROID_NO_DEBUG_INFO.to_string());
        }

        // Common flags and defines for all platforms
        cxx_flags.push("-DUSE_STD_NAMESPACE".to_string());
        // Leptonica and Tesseract install through GNUInstallDirs, which picks
        // lib64 on Fedora, RHEL and similar distributions. Everything below
        // looks for the libraries in <prefix>/lib, so pin the directory.
        additional_defines.push(("CMAKE_INSTALL_LIBDIR".to_string(), "lib".to_string()));
        additional_defines.push((
            "CMAKE_POSITION_INDEPENDENT_CODE".to_string(),
            "ON".to_string(),
        ));

        (cxx_flags, additional_defines)
    }

    /// A flag that makes Tesseract 5.5.5 link for ARM64 with MSVC.
    ///
    /// Since 5.5.5 simddetect.cpp refers to the NEON functions whenever the
    /// compiler defines `__ARM_ARCH_ISA_A64`, which MSVC 19.52 (Visual Studio
    /// 2026) does. The functions are not there: Tesseract's CMake files do
    /// not build the NEON sources for "ARM64", the processor name on Windows,
    /// and MSVC cannot compile two of the three. Linking ends with eight
    /// unresolved externals.
    ///
    /// `/U` does not remove this macro. A header with `#undef` that is
    /// included ahead of every source file does, and Tesseract then uses its
    /// generic code, as 5.5.2 did on this target.
    ///
    /// Remove this when the bundled Tesseract links without it. That takes a
    /// release whose NEON code builds with MSVC (see
    /// tesseract-ocr/tesseract#4635) or one that no longer refers to it there.
    fn hide_arm_isa_macro() -> String {
        let header = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR not set"))
            .join("hide_arm_arch_isa_a64.h");
        fs::write(&header, "#undef __ARM_ARCH_ISA_A64\n")
            .unwrap_or_else(|e| panic!("Failed to write {}: {}", header.display(), e));
        // Forward slashes, because CMake writes the flags into CMake files,
        // where a backslash starts an escape sequence. Quotes for spaces.
        format!("/FI\"{}\"", header.display().to_string().replace('\\', "/"))
    }

    /// The oldest macOS the C++ code can target: the first release with
    /// `std::filesystem`, which Tesseract 5.x uses.
    const MIN_MACOS_DEPLOYMENT_TARGET: &str = "10.15";

    /// The macOS version to compile for: `MACOSX_DEPLOYMENT_TARGET` when it
    /// asks for 10.15 or later, otherwise 10.15.
    fn macos_deployment_target() -> String {
        static TARGET: OnceLock<String> = OnceLock::new();
        TARGET.get_or_init(resolve_macos_deployment_target).clone()
    }

    fn resolve_macos_deployment_target() -> String {
        println!("cargo:rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
        let Some(requested) = env::var("MACOSX_DEPLOYMENT_TARGET")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
        else {
            return MIN_MACOS_DEPLOYMENT_TARGET.to_string();
        };

        let minimum = parse_macos_version(MIN_MACOS_DEPLOYMENT_TARGET);
        if parse_macos_version(&requested).is_some_and(|version| Some(version) >= minimum) {
            return requested;
        }

        // rustc and packaging tools keep the requested value, so the result
        // claims to run on systems where the C++ code cannot.
        println!(
            "cargo:warning=MACOSX_DEPLOYMENT_TARGET is {}, but Tesseract needs macOS {} or later. \
             The bundled libraries are built for {}.",
            requested, MIN_MACOS_DEPLOYMENT_TARGET, MIN_MACOS_DEPLOYMENT_TARGET
        );
        MIN_MACOS_DEPLOYMENT_TARGET.to_string()
    }

    /// `major.minor` of a macOS version such as `10.15`, `11` or `13.0.1`.
    fn parse_macos_version(version: &str) -> Option<(u32, u32)> {
        let mut parts = version.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = match parts.next() {
            Some(minor) => minor.parse().ok()?,
            None => 0,
        };
        Some((major, minor))
    }

    /// The NDK toolchain file compiles with `-g` in every build type and
    /// leaves stripping to the packaging of the app. That makes the two
    /// libraries about 100 MB per ABI, so switch it off again, as in the
    /// release builds for the other targets.
    const ANDROID_NO_DEBUG_INFO: &str = "-g0";

    /// Where the README explains how to set up a build for Android.
    const ANDROID_SETUP_HINT: &str = "See \"Android\" in the README for the ways to configure \
         the NDK toolchain.";

    /// What a build for Android takes from the toolchain that is configured
    /// for the target.
    struct Android {
        /// The API level the C compiler compiles for.
        api_level: u32,
        /// Root directory of the NDK whose CMake toolchain file is used.
        /// `None` when the environment names a toolchain file for the
        /// `cmake` crate, and when the build runs on Android itself.
        ndk: Option<PathBuf>,
    }

    /// The Android settings of this build, or `None` for other targets.
    fn android() -> Option<&'static Android> {
        static ANDROID: OnceLock<Option<Android>> = OnceLock::new();
        ANDROID
            .get_or_init(|| (target_cfg("OS") == "android").then(resolve_android))
            .as_ref()
    }

    fn resolve_android() -> Android {
        let target = env::var("TARGET").expect("TARGET not set");
        // The compiler the cc crate selects for the target, from
        // CC_<target>, TARGET_CC or CC. cargo-ndk and Tauri set these, and
        // the cmake crate takes the flags for the C and C++ builds from the
        // same place.
        let compiler = cc::Build::new().get_compiler();

        // There is no minimum to check. Both libraries build for every level
        // the NDK offers, and below 21 it is Rust's standard library that
        // does not link.
        let api_level = android_api_level(&compiler, &target);

        // A toolchain file named in the environment stays in charge, and a
        // build on Android itself has a native compiler and no NDK.
        let ndk = if cfg!(target_os = "android") || cmake_env("CMAKE_TOOLCHAIN_FILE").is_some() {
            None
        } else {
            Some(find_ndk(&compiler).unwrap_or_else(|| {
                panic!(
                    "Cannot find the Android NDK that {} belongs to. Set ANDROID_NDK_HOME to \
                     the NDK directory. {}",
                    compiler.path().display(),
                    ANDROID_SETUP_HINT
                )
            }))
        };

        Android { api_level, ndk }
    }

    /// The API level `compiler` compiles for, read from the macro clang
    /// predefines when the target triple carries one, as in
    /// `aarch64-linux-android24`. The NDK's `<triple><level>-clang` wrappers
    /// and cargo-ndk's `--target` flag both end up there.
    fn android_api_level(compiler: &cc::Tool, target: &str) -> u32 {
        let source = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR not set"))
            .join("android_api_level.c");
        fs::write(&source, "")
            .unwrap_or_else(|e| panic!("Failed to write {}: {}", source.display(), e));

        let output = compiler
            .to_command()
            .arg("-E")
            .arg("-dM")
            .arg(&source)
            .output()
            .unwrap_or_else(|e| {
                panic!(
                    "Cannot run the C compiler for {} ({}): {}. {}",
                    target,
                    compiler.path().display(),
                    e,
                    ANDROID_SETUP_HINT
                )
            });
        if !output.status.success() {
            panic!(
                "The C compiler for {} ({}) failed: {}. {}",
                target,
                compiler.path().display(),
                String::from_utf8_lossy(&output.stderr).trim(),
                ANDROID_SETUP_HINT
            );
        }

        String::from_utf8_lossy(&output.stdout)
            .lines()
            .find_map(|line| line.strip_prefix("#define __ANDROID_MIN_SDK_VERSION__ "))
            .and_then(|level| level.trim().parse().ok())
            .unwrap_or_else(|| {
                let target_env = target.replace('-', "_");
                panic!(
                    "The C compiler for {} ({}) does not say which Android API level it \
                     compiles for. Use one of the NDK's <triple><level>-clang compilers, or add \
                     --target=<triple><level> to CFLAGS_{} and CXXFLAGS_{}. {}",
                    target,
                    compiler.path().display(),
                    target_env,
                    target_env,
                    ANDROID_SETUP_HINT
                )
            })
    }

    /// Root directory of the NDK: the one `compiler` is part of, otherwise
    /// the one the environment names.
    fn find_ndk(compiler: &cc::Tool) -> Option<PathBuf> {
        fn is_ndk(dir: &Path) -> bool {
            ndk_toolchain_file(dir).is_file()
        }

        // The resource directory is inside the installation of the clang
        // that really runs, also when the compiler is found through PATH or
        // is one of the wrapper scripts.
        let from_compiler = compiler
            .to_command()
            .arg("-print-resource-dir")
            .output()
            .ok()
            .filter(|output| output.status.success())
            .and_then(|output| {
                let resource_dir = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
                resource_dir
                    .ancestors()
                    .find(|dir| is_ndk(dir))
                    .map(Path::to_path_buf)
            });

        const NDK_VARS: [&str; 4] = [
            "ANDROID_NDK_HOME",
            "ANDROID_NDK_ROOT",
            "ANDROID_NDK",
            "NDK_HOME",
        ];
        for var in NDK_VARS {
            println!("cargo:rerun-if-env-changed={}", var);
        }
        from_compiler.or_else(|| {
            NDK_VARS
                .iter()
                .filter_map(|var| env_path(var))
                .find(|dir| is_ndk(dir))
        })
    }

    fn ndk_toolchain_file(ndk: &Path) -> PathBuf {
        ndk.join("build")
            .join("cmake")
            .join("android.toolchain.cmake")
    }

    /// The NDK's name for the ABI of the target.
    fn android_abi() -> &'static str {
        match target_cfg("ARCH").as_str() {
            "aarch64" => "arm64-v8a",
            "arm" => "armeabi-v7a",
            "x86" => "x86",
            "x86_64" => "x86_64",
            "riscv64" => "riscv64",
            arch => panic!("No Android ABI is known for the architecture {}", arch),
        }
    }

    /// Write a CMake package that stands in for the `ndk_compat` library of
    /// google/cpu_features and return the directory to find it in.
    ///
    /// Tesseract's CMakeLists.txt requires that package on Android. Its
    /// sources include the header only when `HAVE_ANDROID_GETCPUFAMILY` is
    /// defined, which the CMake build never does, so an empty target is all
    /// that is needed.
    fn write_cpu_features_stub(cargo_out_dir: &Path) -> PathBuf {
        // Laid out like an installed cpu_features, because Tesseract adds
        // ../../../include/ndk_compat, seen from the package file, to the
        // include path.
        let prefix = cargo_out_dir.join("cpu_features");
        let config_dir = prefix
            .join("lib")
            .join("cmake")
            .join("CpuFeaturesNdkCompat");
        let include_dir = prefix.join("include").join("ndk_compat");
        for dir in [&config_dir, &include_dir] {
            fs::create_dir_all(dir)
                .unwrap_or_else(|e| panic!("Failed to create {}: {}", dir.display(), e));
        }
        let config = config_dir.join("CpuFeaturesNdkCompatConfig.cmake");
        fs::write(
            &config,
            "if(NOT TARGET CpuFeatures::ndk_compat)\n\
             \x20 add_library(CpuFeatures::ndk_compat INTERFACE IMPORTED)\n\
             endif()\n",
        )
        .unwrap_or_else(|e| panic!("Failed to write {}: {}", config.display(), e));
        config_dir
    }

    /// A variable the `cmake` crate reads from the environment, under the
    /// names it tries for a cross build.
    fn cmake_env(name: &str) -> Option<std::ffi::OsString> {
        let target = env::var("TARGET").unwrap_or_default();
        let vars = [
            format!("{}_{}", name, target),
            format!("{}_{}", name, target.replace('-', "_")),
            format!("TARGET_{}", name),
            name.to_string(),
        ];
        for var in &vars {
            println!("cargo:rerun-if-env-changed={}", var);
        }
        vars.iter().find_map(env::var_os)
    }

    /// A path for a CMake definition, with forward slashes. A backslash can
    /// end up as an escape sequence in the files CMake generates.
    fn cmake_path(path: &Path) -> String {
        path.display().to_string().replace('\\', "/")
    }

    /// Set the CMake generator where the default of the `cmake` crate does
    /// not fit. Only Windows hosts need that, and `cfg!` describes the host.
    fn select_generator(config: &mut Config) {
        if !cfg!(target_os = "windows") {
            return;
        }

        let Some(android) = android() else {
            // Use NMake on Windows for better compatibility
            if env::var("VSINSTALLDIR").is_ok() {
                config.generator("NMake Makefiles");
            }
            return;
        };

        // CMake defaults to Visual Studio here, and that generator does not
        // get through the configuration for Android. A generator named in
        // the environment stays.
        if cmake_env("CMAKE_GENERATOR").is_some() {
            return;
        }
        let ninja = Command::new("ninja")
            .arg("--version")
            .output()
            .is_ok_and(|output| output.status.success());
        let ndk_make = android
            .ndk
            .as_ref()
            .map(|ndk| {
                ndk.join("prebuilt")
                    .join("windows-x86_64")
                    .join("bin")
                    .join("make.exe")
            })
            .filter(|make| make.is_file());
        if ninja {
            config.generator("Ninja");
        } else if let Some(make) = ndk_make {
            config
                .generator("MinGW Makefiles")
                .define("CMAKE_MAKE_PROGRAM", cmake_path(&make));
        } else {
            panic!(
                "Building for Android on Windows needs Ninja on PATH, or a generator named in \
                 CMAKE_GENERATOR"
            );
        }
    }

    /// The shim for the Tesseract built here, compiled with the flags that
    /// Tesseract was compiled with.
    fn build_bundled_shim(tesseract_install_dir: &Path, cxx_flags: &[String]) {
        let include_dir = tesseract_install_dir.join("include");
        // A library restored from the cache skips the CMake install, so the
        // headers are only there if an earlier build left them.
        let header = include_dir.join("tesseract").join("capi.h");
        if !header.exists() {
            panic!(
                "{} is missing, although the Tesseract library is there. \
                 Set CARGO_CLEAN=1 for one build to compile Tesseract again.",
                header.display()
            );
        }
        crate::build_shim(&[include_dir], cxx_flags);
    }

    fn explicit_openmp_linking() -> bool {
        match target_cfg("OS").as_str() {
            // MSVC embeds the runtime linker directives in the archive.
            "windows" if target_cfg("ENV") == "msvc" => false,
            // Rust links the Tesseract archive directly on other targets.
            _ => true,
        }
    }

    fn emit_link_directives(leptonica_install_dir: &Path, tesseract_install_dir: &Path) {
        println!(
            "cargo:rustc-link-search=native={}",
            leptonica_install_dir.join("lib").display()
        );
        println!("cargo:rustc-link-lib=static=leptonica");
        println!(
            "cargo:rustc-link-search=native={}",
            tesseract_install_dir.join("lib").display()
        );
        println!("cargo:rustc-link-lib=static=tesseract");

        link_cxx_runtime();
        match target_cfg("OS").as_str() {
            "linux" => {
                println!("cargo:rustc-link-lib=pthread");
                println!("cargo:rustc-link-lib=m");
                println!("cargo:rustc-link-lib=dl");
            }
            "freebsd" => {
                println!("cargo:rustc-link-lib=pthread");
                println!("cargo:rustc-link-lib=m");
            }
            _ => {}
        }

        println!(
            "cargo:rustc-link-search=native={}",
            env::var("OUT_DIR").unwrap()
        );
    }

    fn require_openmp_runtime_in_cmake_cache(cmake_cache: &Path) -> Option<PathBuf> {
        let contents = fs::read_to_string(cmake_cache).unwrap_or_else(|error| {
            panic!(
                "Cannot verify OpenMP detection in {}: {error}",
                cmake_cache.display()
            )
        });
        let cmake_value = |prefix| {
            contents.lines().find_map(|line| {
                line.strip_prefix(prefix)
                    .filter(|value| *value != "NOTFOUND" && !value.ends_with("-NOTFOUND"))
            })
        };
        let flags = cmake_value("OpenMP_CXX_FLAGS:STRING=");
        let names = cmake_value("OpenMP_CXX_LIB_NAMES:STRING=");
        // Tesseract's find_package(OpenMP) requires both enabled languages.
        let c_found = cmake_value("OpenMP_C_FLAGS:STRING=").is_some()
            && cmake_value("OpenMP_C_LIB_NAMES:STRING=").is_some();
        let explicit = explicit_openmp_linking();
        let runtime = names.and_then(|names| find_openmp_library(&contents, names));
        if !c_found || flags.is_none() || names.is_none() || (explicit && runtime.is_none()) {
            let compiler = cc::Build::new().cpp(true).get_compiler();
            let hint = match target_cfg("OS").as_str() {
                "macos" => "Install Homebrew libomp and set OpenMP_ROOT to its prefix.",
                "linux" if compiler.is_like_clang() => "Install LLVM OpenMP development files (libomp-dev on Debian/Ubuntu).",
                "linux" => "Install the GCC development toolchain and its libgomp runtime.",
                "windows" => "Install a recent MSVC C++ toolset with LLVM OpenMP support and use CMake 3.30 or later.",
                _ => "Install the OpenMP development files for the configured C++ compiler.",
            };
            panic!(
                "OpenMP was requested, but CMake did not find usable C++ OpenMP support for {} (see {}). {}",
                compiler.path().display(),
                cmake_cache.display(),
                hint
            );
        }
        if explicit {
            runtime
        } else {
            None
        }
    }

    //helps require_openmp_runtime_in_cmake_cache() parse CMakeCache.txt
    fn find_openmp_library(contents: &str, library_names: &str) -> Option<PathBuf> {
        library_names
            .split(';')
            // OpenMP_CXX_LIB_NAMES may also contain dependencies such as pthread.
            // Select the runtime-like entry: commonly gomp, libomp, or iomp5.
            .filter(|name| name.contains("omp"))
            .find_map(|name| {
                let key = format!("OpenMP_{name}_LIBRARY:FILEPATH=");
                contents.lines().find_map(|line| {
                    line.strip_prefix(&key).map(PathBuf::from).filter(|path| {
                        path.is_absolute() && path.is_file() && library_link_name(path).is_some()
                    })
                })
            })
    }

    /// Converts a library filename into the name expected by `rustc-link-lib`
    /// by removing an optional `lib` prefix and a recognized library suffix.
    ///
    /// For example, `libiomp5.so` becomes `iomp5`. CMake may select runtimes
    /// other than the usual `omp` and `gomp`.
    fn library_link_name(library_path: &Path) -> Option<String> {
        let file_name = library_path.file_name()?.to_str()?;
        let name = file_name.strip_prefix("lib").unwrap_or(file_name);
        let suffix = [".so", ".dylib", ".a", ".lib"]
            .iter()
            .filter_map(|suffix| name.find(suffix))
            .min()
            .unwrap_or(name.len());
        (suffix > 0).then(|| name[..suffix].to_string())
    }

    fn find_static_gomp() -> PathBuf {
        assert!(
            target_cfg("OS") == "linux",
            "gomp-static requires a Linux target"
        );
        let compiler = cc::Build::new().cpp(true).get_compiler();
        assert!(
            compiler.is_like_gnu(),
            "gomp-static requires GCC for bundled Tesseract (set CC=gcc and CXX=g++ for a native Linux build)"
        );
        let output = compiler
            .to_command()
            .arg("-print-file-name=libgomp.a")
            .output()
            .expect("Failed to query the GCC toolchain for libgomp.a");
        let archive = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
        assert!(
            output.status.success() && archive.is_absolute() && archive.is_file(),
            "gomp-static could not find libgomp.a using {}. Install the GCC development files that provide the archive.",
            compiler.path().display()
        );
        println!("cargo:rerun-if-changed={}", archive.display());
        archive
    }

    fn emit_openmp_link_directives(library_path: &Path) {
        // Rust links the static Tesseract archive directly, so supply CMake's
        // transitive OpenMP link dependency explicitly.
        let search_dir = library_path.parent().expect("absolute runtime path");
        let runtime = library_link_name(library_path).expect("validated OpenMP library name");
        println!("cargo:rustc-link-search=native={}", search_dir.display());
        if library_path.extension().is_some_and(|ext| ext == "a") {
            println!("cargo:rustc-link-lib=static={}", runtime);
        } else {
            println!("cargo:rustc-link-lib={}", runtime);
        }
    }

    /// Sources named by `var`: a directory, or a zip archive. `None` when the
    /// variable is not set.
    fn supplied_source(var: &str) -> Option<PathBuf> {
        println!("cargo:rerun-if-env-changed={}", var);
        let path = env_path(var)?;
        // As for the cache directory: the build script does not run where
        // cargo was started, so a relative path would point somewhere else.
        if !path.is_absolute() {
            panic!("{} must be an absolute path, got {}", var, path.display());
        }
        if !path.exists() {
            panic!("{} is set to {}, which does not exist", var, path.display());
        }
        Some(path)
    }

    /// The source tree to build `source` from. Supplied sources are used
    /// where they are, or unpacked into `OUT_DIR` when they are an archive.
    /// Otherwise the sources come from the cache directory and are
    /// downloaded on first use, which takes the `download` feature.
    ///
    /// Only a download is checked against the pinned digest. Supplied
    /// sources and a directory that is already in the cache were put there
    /// by the user or a packager and are used as they are.
    ///
    /// The exception is a directory in the cache that this build script
    /// unpacked itself. It has the digest of its sources recorded in a file
    /// next to it (see digest_file()). When that is not the pinned digest,
    /// the directory holds what an earlier bundled version downloaded, or
    /// what an interrupted run left behind, and it is fetched again.
    fn source_dir(
        source: &Source,
        supplied: Option<&Path>,
        third_party_dir: &Path,
        cargo_out_dir: &Path,
    ) -> PathBuf {
        let name = source.name;
        let Some(supplied) = supplied else {
            let dir = third_party_dir.join(name);
            let digest_file = digest_file(third_party_dir, name);
            let outdated = fs::read_to_string(&digest_file)
                .is_ok_and(|recorded| recorded.trim() != source.sha256);
            if dir.exists() && !outdated {
                println!("cargo:warning=Using existing {} source", name);
            } else {
                #[cfg(not(feature = "download"))]
                panic!(
                    "The {} {} sources are not on disk, and tesseract-rs is built without \
                     the `download` feature. Set {} to a source directory or a zip archive, \
                     place the unpacked sources in {}, or enable the `download` feature.{}",
                    name,
                    source.version,
                    source.src_var,
                    dir.display(),
                    if outdated {
                        format!(
                            " According to {}, the directory holds other sources. \
                             Remove that file when you replace them.",
                            digest_file.display()
                        )
                    } else {
                        String::new()
                    }
                );
                #[cfg(feature = "download")]
                {
                    fs::create_dir_all(third_party_dir)
                        .expect("Failed to create third_party directory");
                    if outdated {
                        println!(
                            "cargo:warning=The {} sources in the cache are not those of {}. \
                             Fetching them again",
                            name, source.version
                        );
                        // The libraries compiled from the other sources
                        // must not be taken from the cache either.
                        if let Some(version_dir) = third_party_dir.parent() {
                            remove_compiled_libraries(version_dir);
                        }
                    }
                    download_and_extract(third_party_dir, source);
                }
            }
            println!("cargo:rerun-if-changed={}", dir.display());
            return dir;
        };

        println!(
            "cargo:warning=Using {} source from {}",
            name,
            supplied.display()
        );
        // Watch what the user gave us. The unpacked copy of an archive is
        // rewritten by every run and would make cargo run this script again
        // each time.
        println!("cargo:rerun-if-changed={}", supplied.display());
        let dir = if supplied.is_dir() {
            supplied.to_path_buf()
        } else {
            let dir = cargo_out_dir.join("src").join(name);
            extract_archive(supplied, &dir, name);
            dir
        };
        if !dir.join("CMakeLists.txt").exists() {
            panic!(
                "{} does not look like the {} sources: no CMakeLists.txt at the top level",
                supplied.display(),
                name
            );
        }
        dir
    }

    /// The file that records which sources this build script unpacked into
    /// `third_party/<name>`: their digest, or `incomplete` while they are
    /// being unpacked. A source directory that someone else placed in the
    /// cache has no such file.
    fn digest_file(third_party_dir: &Path, name: &str) -> PathBuf {
        third_party_dir.join(format!("{}.digest", name))
    }

    /// Remove everything that was compiled from the sources in the cache,
    /// for every target: all of the crate version's directory except the
    /// sources.
    #[cfg(feature = "download")]
    fn remove_compiled_libraries(version_dir: &Path) {
        let Ok(entries) = fs::read_dir(version_dir) else {
            return;
        };
        for entry in entries.flatten() {
            if entry.file_name() != "third_party" {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }

    /// How often a download is attempted before the build gives up.
    #[cfg(feature = "download")]
    const DOWNLOAD_ATTEMPTS: u32 = 4;

    /// Why a download did not succeed.
    #[cfg(feature = "download")]
    enum DownloadError {
        /// An answer that asking again will not change, such as 404.
        Status(reqwest::StatusCode),
        /// A network error, a timeout, or a status servers use when they are
        /// overloaded.
        Transient(String),
    }

    #[cfg(feature = "download")]
    fn http_client() -> reqwest::blocking::Client {
        reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(30))
            .timeout(Duration::from_secs(300))
            .build()
            .expect("Failed to create HTTP client")
    }

    /// Download `url` into the file `dest` and return its size.
    ///
    /// Failures that can pass on their own are tried again after a pause.
    /// GitHub answers with a 5xx or drops a connection every now and then,
    /// and that should not fail a build.
    #[cfg(feature = "download")]
    fn download(
        client: &reqwest::blocking::Client,
        url: &str,
        dest: &Path,
    ) -> Result<u64, DownloadError> {
        let mut attempt = 1;
        loop {
            let reason = match download_once(client, url, dest) {
                Ok(bytes) => return Ok(bytes),
                Err(DownloadError::Transient(reason)) if attempt < DOWNLOAD_ATTEMPTS => reason,
                Err(error) => {
                    let _ = fs::remove_file(dest);
                    return Err(error);
                }
            };
            let pause = Duration::from_secs(1 << attempt);
            println!(
                "cargo:warning=Downloading {} failed ({}). Attempt {} of {} follows in {} s",
                url,
                reason,
                attempt + 1,
                DOWNLOAD_ATTEMPTS,
                pause.as_secs()
            );
            std::thread::sleep(pause);
            attempt += 1;
        }
    }

    #[cfg(feature = "download")]
    fn download_once(
        client: &reqwest::blocking::Client,
        url: &str,
        dest: &Path,
    ) -> Result<u64, DownloadError> {
        let mut response = client
            .get(url)
            .send()
            .map_err(|e| DownloadError::Transient(error_chain(&e)))?;

        let status = response.status();
        if !status.is_success() {
            let transient = status.is_server_error()
                || status == reqwest::StatusCode::TOO_MANY_REQUESTS
                || status == reqwest::StatusCode::REQUEST_TIMEOUT;
            return Err(if transient {
                DownloadError::Transient(format!("HTTP {}", status))
            } else {
                DownloadError::Status(status)
            });
        }

        let mut file = fs::File::create(dest)
            .unwrap_or_else(|e| panic!("Failed to create {}: {}", dest.display(), e));
        response
            .copy_to(&mut file)
            .map_err(|e| DownloadError::Transient(error_chain(&e)))
    }

    /// An error with its causes. reqwest keeps the part that says what went
    /// wrong, such as "connection refused", in the source chain.
    #[cfg(feature = "download")]
    fn error_chain(error: &dyn std::error::Error) -> String {
        let mut text = error.to_string();
        let mut source = error.source();
        while let Some(cause) = source {
            text.push_str(": ");
            text.push_str(&cause.to_string());
            source = cause.source();
        }
        text
    }

    /// Download `name` into the file `dest` from the first of `urls` that
    /// delivers what was pinned. `check` looks at the downloaded file and
    /// says what is wrong with it.
    ///
    /// A location is given up when it still fails after its retries, when it
    /// answers with a status such as 404, and when its file does not pass
    /// the check. The next one is tried then.
    ///
    /// When all of them fail nothing is left at `dest`, so that a later
    /// build cannot take a rejected file for a good one. The error has a
    /// line for every location with the reason it failed.
    #[cfg(feature = "download")]
    fn fetch(
        client: &reqwest::blocking::Client,
        name: &str,
        urls: &[String],
        dest: &Path,
        check: impl Fn(&Path) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut failures = Vec::new();
        for url in urls {
            println!("cargo:warning=Downloading {} from {}", name, url);
            let result = match download(client, url, dest) {
                Ok(_) => check(dest),
                Err(DownloadError::Status(status)) => Err(format!("HTTP {}", status)),
                Err(DownloadError::Transient(reason)) => {
                    Err(format!("{} (after {} attempts)", reason, DOWNLOAD_ATTEMPTS))
                }
            };
            let Err(reason) = result else {
                return Ok(());
            };
            let _ = fs::remove_file(dest);
            println!("cargo:warning={} did not deliver {}: {}", url, name, reason);
            failures.push(format!("  {}: {}", url, reason));
        }
        Err(failures.join("\n"))
    }

    #[cfg(feature = "download")]
    fn download_and_extract(target_dir: &Path, source: &Source) -> PathBuf {
        fs::create_dir_all(target_dir).expect("Failed to create target directory");

        let name = source.name;
        let temp_file = target_dir.join(format!("{}.zip", name));
        // Nothing is unpacked before the archive has been checked.
        let check = |archive: &Path| match tree_digest(archive) {
            Ok(digest) if digest == source.sha256 => Ok(()),
            Ok(digest) => Err(format!(
                "the SHA-256 of the source tree is {}, expected {}",
                digest, source.sha256
            )),
            Err(e) => Err(format!("not a usable zip archive: {}", e)),
        };
        if let Err(failures) = fetch(&http_client(), name, &source.locations(), &temp_file, check) {
            panic!(
                "Failed to download {}. Tried:\n{}\n\
                 See \"Building without network access\" in the README for building \
                 from sources that are already on disk.",
                name, failures
            );
        }
        println!("cargo:warning=Downloaded and verified {}", name);

        // The digest is recorded once everything is unpacked. Until then the
        // file says that the directory is not complete, so that a run that
        // is interrupted here does not leave something a later build uses.
        let digest_file = digest_file(target_dir, name);
        let record = |state: &str| {
            fs::write(&digest_file, format!("{}\n", state))
                .unwrap_or_else(|e| panic!("Failed to write {}: {}", digest_file.display(), e))
        };
        record("incomplete");

        let extract_dir = target_dir.join(name);
        extract_archive(&temp_file, &extract_dir, name);
        record(source.sha256);

        fs::remove_file(temp_file).expect("Failed to remove temporary zip file");

        extract_dir
    }

    /// The SHA-256 of everything `reader` delivers, in lowercase hex.
    #[cfg(feature = "download")]
    fn sha256_hex(mut reader: impl Read) -> std::io::Result<String> {
        let mut hasher = Sha256::new();
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let read = reader.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
        Ok(hex(&hasher.finalize()))
    }

    #[cfg(feature = "download")]
    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{:02x}", byte)).collect()
    }

    /// The digest of the source tree in a zip archive.
    ///
    /// It covers what extract_archive() writes to disk and nothing else: the
    /// paths of the files, without the archive's top-level directory, and
    /// their contents. It is the SHA-256 of a list that has one line per
    /// file,
    ///
    /// ```text
    /// <SHA-256 of the file contents, in hex>  <path>\n
    /// ```
    ///
    /// with two spaces in between, the path written with `/`, and the lines
    /// sorted by the bytes of the path. Directory entries, permissions,
    /// timestamps, the compression, the order of the entries and the name of
    /// the top-level directory do not go into it.
    ///
    /// The archive itself is not pinned: GitHub generates it on request and
    /// does not promise the same bytes every time. scripts/source-digest.py
    /// computes the same digest for an archive or an unpacked tree.
    #[cfg(feature = "download")]
    fn tree_digest(archive_path: &Path) -> Result<String, String> {
        use zip::ZipArchive;

        let file = fs::File::open(archive_path).map_err(|e| e.to_string())?;
        let mut archive = ZipArchive::new(file).map_err(|e| e.to_string())?;

        let mut lines = Vec::new();
        for i in 0..archive.len() {
            let mut file = archive.by_index(i).map_err(|e| e.to_string())?;
            if file.is_dir() {
                continue;
            }
            let file_path = file
                .enclosed_name()
                .ok_or_else(|| format!("unsafe path {:?}", file.name()))?;
            // As in extract_archive(): without the top-level directory.
            let path = file_path
                .components()
                .skip(1)
                .map(|component| component.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            if path.is_empty() {
                continue;
            }
            // A line feed would let two files pass as one line of the list.
            if path.contains('\n') {
                return Err(format!("path {:?} contains a line feed", path));
            }
            let contents = sha256_hex(&mut file).map_err(|e| format!("{}: {}", path, e))?;
            lines.push((path, contents));
        }
        lines.sort();

        let mut hasher = Sha256::new();
        for (path, contents) in &lines {
            hasher.update(format!("{}  {}\n", contents, path));
        }
        Ok(hex(&hasher.finalize()))
    }

    /// Unpack a zip archive into `extract_dir`, replacing what is there. The
    /// archive's top-level directory is dropped, as in the archives GitHub
    /// produces.
    fn extract_archive(archive_path: &Path, extract_dir: &Path, name: &str) {
        use zip::ZipArchive;

        if extract_dir.exists() {
            fs::remove_dir_all(extract_dir).expect("Failed to remove existing directory");
        }
        fs::create_dir_all(extract_dir).expect("Failed to create extraction directory");

        let file = fs::File::open(archive_path)
            .unwrap_or_else(|e| panic!("Failed to open {}: {}", archive_path.display(), e));
        let mut archive = ZipArchive::new(file)
            .unwrap_or_else(|e| panic!("{} is not a zip archive: {}", archive_path.display(), e));

        // Extract files, ignoring the top-level directory
        for i in 0..archive.len() {
            let mut file = archive.by_index(i).unwrap();
            // enclosed_name() returns None for absolute paths and for entries
            // that would resolve outside the extraction directory.
            let file_path = file.enclosed_name().unwrap_or_else(|| {
                panic!(
                    "Refusing to extract unsafe path {:?} from the {} archive",
                    String::from_utf8_lossy(file.name_raw()),
                    name
                )
            });

            // Skip the top-level directory
            let mut components = file_path.components();
            components.next();
            let path = components.as_path();

            if path.as_os_str().is_empty() {
                continue;
            }

            let target_path = extract_dir.join(path);

            if file.is_dir() {
                fs::create_dir_all(target_path).unwrap();
            } else {
                if let Some(parent) = target_path.parent() {
                    fs::create_dir_all(parent).unwrap();
                }
                let mut outfile = fs::File::create(target_path).unwrap();
                std::io::copy(&mut file, &mut outfile).unwrap();
            }
        }
    }

    /// The directory traineddata is downloaded into and embedded from: the
    /// one of the selected variant inside the cache directory.
    pub(crate) fn tessdata_dir() -> PathBuf {
        get_custom_out_dir().join(tessdata_variant().dir_name())
    }

    /// Language codes from the comma-separated variable `var`. Empty when the
    /// variable is unset or names none.
    pub(crate) fn languages_from_env(var: &str) -> Vec<String> {
        println!("cargo:rerun-if-env-changed={}", var);

        let requested = env::var(var).unwrap_or_default();

        let mut languages: Vec<String> = Vec::new();
        for lang in requested.split(',').map(str::trim) {
            if lang.is_empty() {
                continue;
            }
            // The code ends up in a file name, a download URL and a generated
            // string literal, so rule out path separators, quotes and the like.
            if !lang
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
            {
                panic!(
                    "Invalid language code {:?} in {} \
                     (expected codes such as \"eng\" or \"chi_sim\")",
                    lang, var
                );
            }
            if !languages.iter().any(|l| l == lang) {
                languages.push(lang.to_string());
            }
        }
        languages
    }

    /// Languages to download: the ones in `TESSERACT_RS_TESSDATA_LANGUAGES`,
    /// or the default set.
    pub(crate) fn tessdata_languages() -> Vec<String> {
        let languages = languages_from_env(TESSDATA_LANGUAGES_VAR);
        if languages.is_empty() {
            DEFAULT_LANGUAGES.iter().map(|l| l.to_string()).collect()
        } else {
            languages
        }
    }

    /// Fetch `<lang>.traineddata` of the selected variant into its tessdata
    /// directory for every language that is not already there. Without the
    /// `download` feature a missing file stops the build.
    ///
    /// Does nothing when `TESSERACT_RS_SKIP_TESSDATA` is set. Whatever is in
    /// the directory already is still used. Such a file is not verified: it
    /// may be a model of the user's own.
    pub(crate) fn download_tessdata(languages: &[String]) {
        println!("cargo:rerun-if-env-changed=TESSERACT_RS_SKIP_TESSDATA");
        let skip = env::var_os("TESSERACT_RS_SKIP_TESSDATA")
            .is_some_and(|value| !value.is_empty() && value != "0");
        if skip {
            return;
        }

        let tessdata_dir = tessdata_dir();
        fs::create_dir_all(&tessdata_dir).expect("Failed to create Tessdata directory");

        let mut missing = Vec::new();
        for lang in languages {
            let filename = format!("{}.traineddata", lang);
            if tessdata_dir.join(&filename).exists() {
                println!(
                    "cargo:warning={} already exists, skipping download",
                    filename
                );
                continue;
            }
            missing.push((lang.as_str(), filename));
        }
        if missing.is_empty() {
            return;
        }

        #[cfg(not(feature = "download"))]
        panic!(
            "{} has no {}, and tesseract-rs is built without the `download` feature. \
             Place the traineddata there, set TESSERACT_RS_SKIP_TESSDATA=1 to build \
             without it, or enable the `download` feature.",
            tessdata_dir.display(),
            missing
                .iter()
                .map(|(_, filename)| filename.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        #[cfg(feature = "download")]
        fetch_tessdata(&tessdata_dir, &missing);
    }

    /// Download the traineddata in `missing`, pairs of a language and its
    /// file name, into `tessdata_dir`.
    #[cfg(feature = "download")]
    fn fetch_tessdata(tessdata_dir: &Path, missing: &[(&str, String)]) {
        let repository = tessdata_variant().repository();
        let (commit, checksums) = tessdata_variant().pinned();

        // Look up every file before the first download, so that a code the
        // repository does not have stops the build without a request being
        // made.
        let mut files = Vec::new();
        for (lang, filename) in missing {
            let Some((_, sha256)) = checksums.iter().find(|(code, _)| code == lang) else {
                panic!(
                    "No traineddata for language '{}' in {}. The codes are the names of the \
                     .traineddata files at the top level of \
                     https://github.com/tesseract-ocr/{}/tree/{}. \
                     To use a model of your own, place {} in {}.",
                    lang,
                    repository,
                    repository,
                    commit,
                    filename,
                    tessdata_dir.display()
                );
            };
            files.push((filename, *sha256));
        }

        let client = http_client();

        for (filename, sha256) in files {
            let file_path = tessdata_dir.join(filename);

            // Download under a temporary name and rename once the file is
            // complete and verified, so an interrupted build never leaves a
            // truncated file that later builds would treat as already
            // present. The name is unique per process because the directory
            // is shared: another build (a second project, rust-analyzer) may
            // be fetching the same file.
            let partial_path =
                tessdata_dir.join(format!("{}.{}.part", filename, std::process::id()));
            let check = |file: &Path| {
                let actual = fs::File::open(file)
                    .and_then(sha256_hex)
                    .map_err(|e| e.to_string())?;
                if actual == sha256 {
                    Ok(())
                } else {
                    Err(format!("the SHA-256 is {}, expected {}", actual, sha256))
                }
            };
            let urls = tessdata_locations(filename);
            if let Err(failures) = fetch(&client, filename, &urls, &partial_path, check) {
                panic!(
                    "Failed to download {}. Tried:\n{}\n\
                     Set TESSERACT_RS_SKIP_TESSDATA=1 to build without downloading traineddata.",
                    filename, failures
                );
            }

            if let Err(e) = fs::rename(&partial_path, &file_path) {
                let _ = fs::remove_file(&partial_path);
                // Losing the race to a concurrent build is fine as long as
                // the file is there now.
                if !file_path.exists() {
                    panic!("Failed to move {} into place: {}", filename, e);
                }
            }
            println!("cargo:warning={} downloaded", filename);
        }
    }

    /// Whether rustc links the static C runtime for this target
    /// (`-C target-feature=+crt-static`).
    fn crt_static() -> bool {
        env::var("CARGO_CFG_TARGET_FEATURE")
            .map(|features| features.split(',').any(|f| f == "crt-static"))
            .unwrap_or(false)
    }

    /// Directory name for the artifacts of the current target, e.g.
    /// `aarch64-apple-darwin` or `x86_64-pc-windows-msvc-crt-static`.
    fn target_dir_name() -> String {
        let mut name = env::var("TARGET").expect("TARGET not set");
        // The C runtime only changes the compiled libraries on MSVC.
        let msvc = env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc");
        if msvc && crt_static() {
            name.push_str("-crt-static");
        }
        // Objects built for a newer macOS must not be reused by a build that
        // targets an older one.
        if target_cfg("OS") == "macos" {
            let deployment_target = macos_deployment_target();
            if deployment_target != MIN_MACOS_DEPLOYMENT_TARGET {
                name.push_str("-macos");
                name.push_str(&deployment_target);
            }
        }
        // The same holds for Android API levels. The NDK names its
        // compilers this way too: aarch64-linux-android24.
        if let Some(android) = android() {
            name.push_str(&android.api_level.to_string());
        }
        if cfg!(feature = "openmp") {
            name.push_str("-openmp");
        }
        name
    }

    /// Remove the cached libraries and install trees of the current target so
    /// they are rebuilt from scratch.
    fn clean_build_dir(build_dir: &Path) {
        println!("Cleaning build directory: {:?}", build_dir);
        if build_dir.exists() {
            fs::remove_dir_all(build_dir).expect("Failed to remove build directory");
        }
    }

    /// Whether the installed library is byte-identical to the cached one, so a
    /// blocked cache copy can fall back to it instead of forcing a rebuild.
    fn installed_matches_cache(cached: &Path, installed: &Path) -> bool {
        let Ok(cached_meta) = fs::metadata(cached) else {
            return false;
        };
        let Ok(installed_meta) = fs::metadata(installed) else {
            return false;
        };
        if cached_meta.len() != installed_meta.len() {
            return false;
        }
        match (fs::read(cached), fs::read(installed)) {
            (Ok(c), Ok(i)) => c == i,
            _ => false,
        }
    }

    // Returns the runtime library path when an OpenMP CMake cache is
    // supplied and its resolved runtime library exists.
    fn build_or_use_cached<F>(
        name: &str,
        cache_dir: &Path,
        install_dir: &Path,
        cmake_cache: Option<&Path>,
        build_fn: F,
    ) -> Option<PathBuf>
    where
        F: FnOnce(),
    {
        // Expected library name for caching
        let windows = target_cfg("OS") == "windows";
        let lib_name = if windows {
            format!("{}.lib", name)
        } else {
            format!("lib{}.a", name)
        };

        let cached_path = cache_dir.join(&lib_name);
        let out_path = install_dir.join("lib").join(&lib_name);

        // For Windows, check multiple possible library names
        let possible_lib_names: Vec<String> = if windows {
            match name {
                // MSVC debug builds append a "d" suffix to the library name, so
                // list both release and debug variants (see issue #17).
                "leptonica" => vec![
                    "libleptonica.lib".to_string(),
                    "leptonica-static.lib".to_string(),
                    "leptonica-1.87.0.lib".to_string(),
                    "leptonica-1.87.0d.lib".to_string(),
                    "leptonicad.lib".to_string(),
                    "leptonica.lib".to_string(),
                ],
                "tesseract" => vec![
                    "libtesseract.lib".to_string(),
                    "tesseract-static.lib".to_string(),
                    "tesseract55.lib".to_string(),
                    "tesseract54.lib".to_string(),
                    "tesseract53.lib".to_string(),
                    "tesseract55d.lib".to_string(),
                    "tesseract54d.lib".to_string(),
                    "tesseract53d.lib".to_string(),
                    "tesseract.lib".to_string(),
                ],
                _ => vec![format!("{}.lib", name)],
            }
        } else {
            vec![format!("lib{}.a", name)]
        };

        fs::create_dir_all(cache_dir).expect("Failed to create cache directory");
        fs::create_dir_all(out_path.parent().unwrap()).expect("Failed to create output directory");

        // A hit skips CMake and may have no live CMakeCache.txt. Keep the
        // runtime CMake detected, or a marker when MSVC links implicitly.
        // gomp-static can select a different archive at the final Rust link.
        let openmp_metadata = cache_dir.join("cmake-detected-openmp-runtime.txt");
        let metadata = cmake_cache.and_then(|_| fs::read_to_string(&openmp_metadata).ok());
        let cached_openmp_runtime_path = metadata.as_deref().map(PathBuf::from).filter(|path| {
            path.is_absolute() && path.is_file() && library_link_name(path).is_some()
        });
        let openmp_cache_ok = cmake_cache.is_none()
            || if explicit_openmp_linking() {
                cached_openmp_runtime_path.is_some()
            } else {
                metadata.as_deref() == Some("detected")
            };
        let restored = openmp_cache_ok
            && cached_path.exists()
            && match fs::copy(&cached_path, &out_path) {
                Ok(_) => {
                    println!("Using cached {} library", name);
                    true
                }
                // Security software can block the copy even when the
                // installed library already matches the cached archive.
                Err(e) if installed_matches_cache(&cached_path, &out_path) => {
                    println!(
                        "cargo:warning=Cache copy blocked ({}); using identical installed library",
                        e
                    );
                    true
                }
                Err(e) => {
                    println!("cargo:warning=Failed to copy cached library: {}", e);
                    false
                }
            };
        if !restored {
            println!("Building {} library", name);
            build_fn();
            let openmp_runtime_path = cmake_cache.and_then(require_openmp_runtime_in_cmake_cache);

            // Look for the library with various possible names
            let mut found_lib_path = None;
            for lib_name in &possible_lib_names {
                let lib_path = install_dir.join("lib").join(lib_name);
                if lib_path.exists() {
                    println!(
                        "cargo:warning=Found {} library at: {}",
                        name,
                        lib_path.display()
                    );
                    found_lib_path = Some(lib_path);
                    break;
                }
            }

            if let Some(lib_path) = found_lib_path {
                // Refresh a canonical copy left by an earlier build. Skip
                // the copy when CMake already installed under that name.
                if lib_path != out_path {
                    if let Err(e) = fs::copy(&lib_path, &out_path) {
                        println!(
                            "cargo:warning=Failed to copy library to standard location: {}",
                            e
                        );
                    }
                }
                let save_cache = || -> std::io::Result<()> {
                    if cmake_cache.is_none() {
                        return fs::copy(&lib_path, &cached_path).map(|_| ());
                    }
                    // Publish the archive last so a partial write cannot become a hit.
                    match fs::remove_file(&cached_path) {
                        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                        _ => {}
                    }
                    // save detected OpenMP runtime path in cache
                    // or "detected" when OpenMP runtime is linked implicitly
                    let metadata = openmp_runtime_path
                        .as_deref()
                        .map_or_else(|| "detected".into(), Path::to_string_lossy);
                    fs::write(&openmp_metadata, metadata.as_bytes())?;
                    let pending_archive =
                        cached_path.with_extension(format!("{}.part", std::process::id()));
                    fs::copy(&lib_path, &pending_archive)?;
                    fs::rename(&pending_archive, &cached_path)
                };
                if let Err(e) = save_cache() {
                    println!("cargo:warning=Failed to cache library: {}", e);
                }
                return openmp_runtime_path;
            } else {
                println!(
                    "cargo:warning=Library {} not found! Searched for: {:?}",
                    name, possible_lib_names
                );
                println!(
                    "cargo:warning=In directory: {}",
                    install_dir.join("lib").display()
                );
                // List files in lib directory for debugging
                if let Ok(entries) = fs::read_dir(install_dir.join("lib")) {
                    println!("cargo:warning=Files in lib directory:");
                    for entry in entries.flatten() {
                        println!("cargo:warning=  - {}", entry.file_name().to_string_lossy());
                    }
                }
            }
            return None;
        }
        cached_openmp_runtime_path
    }
}

#[cfg(feature = "use-system-tesseract")]
mod system_tesseract {
    use std::env;
    use std::fs;
    use std::path::{Path, PathBuf};

    /// Link against a system-installed Tesseract (Homebrew, libtesseract-dev,
    /// vcpkg, etc.) instead of compiling the bundled sources. Returns the
    /// directories that hold its headers.
    ///
    /// MSVC targets look in a vcpkg tree first and ask pkg-config when vcpkg
    /// has no Tesseract. Every other target uses pkg-config to locate
    /// `tesseract.pc`; leptonica is pulled in transitively via the
    /// `Requires:` entry. libtesseract is C++, so the C++ standard library
    /// runtime is linked explicitly.
    pub fn link_system_tesseract() -> Vec<PathBuf> {
        let include_paths = if crate::target_cfg("ENV") == "msvc" {
            link_msvc()
        } else {
            pkg_config::Config::new()
                .probe("tesseract")
                .expect("use-system-tesseract requires the Tesseract development library (e.g. `brew install tesseract` or `apt install libtesseract-dev`)")
                .include_paths
        };

        crate::link_cxx_runtime();
        if matches!(crate::target_cfg("OS").as_str(), "linux" | "freebsd") {
            println!("cargo:rustc-link-lib=pthread");
        }
        include_paths
    }

    /// Windows libraries that the static libraries of vcpkg's Tesseract port
    /// and of its dependencies need. vcpkg records which ports a port depends
    /// on, but not the system libraries, so they are listed here: the ones
    /// that the `.pc` files of curl, libarchive and OpenSSL name with the
    /// default features of the port. A library nothing uses costs nothing.
    const VCPKG_SYSTEM_LIBS: &[&str] = &[
        "advapi32", "bcrypt", "crypt32", "iphlpapi", "secur32", "user32", "uuid", "ws2_32",
        "xmllite",
    ];

    /// vcpkg first, then pkg-config. When neither has Tesseract the build
    /// stops with what both of them said.
    fn link_msvc() -> Vec<PathBuf> {
        let triplet = vcpkg_triplet();
        let vcpkg_error = match link_vcpkg(&triplet) {
            Ok(include_paths) => return include_paths,
            Err(error) => error,
        };
        let pkg_config_error = match link_pkg_config_msvc() {
            Ok(include_paths) => return include_paths,
            Err(error) => error,
        };

        panic!(
            "use-system-tesseract found no Tesseract.\n\nvcpkg: {}\n{}\npkg-config: {}",
            vcpkg_error,
            vcpkg_advice(&vcpkg_error, &triplet),
            pkg_config_error
        );
    }

    /// What to do about a failed vcpkg lookup, for the error message.
    fn vcpkg_advice(error: &vcpkg::Error, triplet: &str) -> String {
        match error {
            // vcpkg was switched off on purpose.
            vcpkg::Error::DisabledByEnv(_) => String::new(),
            vcpkg::Error::RequiredEnvMissing(_) => format!(
                "The triplet {} holds DLLs. Set VCPKGRS_DYNAMIC=1 to link against them.\n",
                triplet
            ),
            _ => {
                let root = match env::var_os("VCPKG_ROOT") {
                    Some(root) => format!(
                        "VCPKG_ROOT is {}. Install Tesseract for this build there:",
                        Path::new(&root).display()
                    ),
                    None => "Set VCPKG_ROOT to a vcpkg directory and install Tesseract for \
                             this build there:"
                        .to_string(),
                };
                let mut advice = format!("{}\n\n    vcpkg install tesseract:{}\n", root, triplet);
                let installed = installed_triplets();
                if !installed.is_empty() {
                    advice.push_str(&format!(
                        "\nIt has Tesseract for: {}.\n\
                         The triplet follows the C runtime of the build: \
                         <arch>-windows-static with `-C target-feature=+crt-static`, \
                         <arch>-windows-static-md without it, and <arch>-windows (DLLs) when \
                         VCPKGRS_DYNAMIC is set. VCPKGRS_TRIPLET overrides it.\n",
                        installed.join(", ")
                    ));
                }
                advice
            }
        }
    }

    /// The vcpkg triplet to look in, chosen the way the `vcpkg` crate does,
    /// so that every crate in a build that uses vcpkg reads the same tree:
    /// `VCPKGRS_TRIPLET` when it is set, otherwise the static libraries that
    /// match the C runtime of the build, or the DLLs with `VCPKGRS_DYNAMIC`.
    fn vcpkg_triplet() -> String {
        if let Some(triplet) = env::var("VCPKGRS_TRIPLET")
            .ok()
            .filter(|triplet| !triplet.is_empty())
        {
            return triplet;
        }
        let arch = match crate::target_cfg("ARCH").as_str() {
            "x86_64" => "x64".to_string(),
            "aarch64" => "arm64".to_string(),
            arch => arch.to_string(),
        };
        let linkage = if crt_static() {
            "-static"
        } else if env::var_os("VCPKGRS_DYNAMIC").is_some() {
            ""
        } else {
            "-static-md"
        };
        format!("{}-windows{}", arch, linkage)
    }

    /// Whether rustc links the static C runtime for this target
    /// (`-C target-feature=+crt-static`).
    fn crt_static() -> bool {
        crate::target_cfg("FEATURE")
            .split(',')
            .any(|feature| feature == "crt-static")
    }

    /// Whether the libraries of a vcpkg triplet use the static C runtime.
    /// `None` when the name does not say, as for a custom triplet.
    fn triplet_crt_static(triplet: &str) -> Option<bool> {
        let (_, linkage) = triplet.split_once("-windows")?;
        match linkage.strip_suffix("-release").unwrap_or(linkage) {
            "" | "-static-md" => Some(false),
            "-static" => Some(true),
            _ => None,
        }
    }

    /// Find the `tesseract` port for `triplet` and link it with every port
    /// it depends on.
    fn link_vcpkg(triplet: &str) -> Result<Vec<PathBuf>, vcpkg::Error> {
        for var in [
            "VCPKG_ROOT",
            "VCPKGRS_TRIPLET",
            "VCPKGRS_DYNAMIC",
            "VCPKGRS_DISABLE",
            "VCPKGRS_NO_TESSERACT",
        ] {
            println!("cargo:rerun-if-env-changed={}", var);
        }

        let library = vcpkg::Config::new()
            .cargo_metadata(false)
            .target_triplet(triplet)
            .find_package("tesseract")?;

        // Libraries built against the dynamic C runtime do not link into a
        // program that uses the static one: the linker misses the `__imp_`
        // symbols of the runtime. The other way round links, with a warning
        // that cargo does not show, and leaves two C runtimes in the
        // program. Only VCPKGRS_TRIPLET can cause either, the default
        // follows the build.
        if let Some(triplet_static) = triplet_crt_static(triplet) {
            if triplet_static != crt_static() {
                let (theirs, ours) = if triplet_static {
                    ("static", "dynamic")
                } else {
                    ("dynamic", "static")
                };
                panic!(
                    "The vcpkg triplet {} is built against the {} C runtime, but this build \
                     links the {} one. Build {} `-C target-feature=+crt-static`, or choose \
                     another triplet with VCPKGRS_TRIPLET.",
                    triplet,
                    theirs,
                    ours,
                    if triplet_static { "with" } else { "without" }
                );
            }
        }

        let mut tesseract = None;
        for line in &library.cargo_metadata {
            match line.strip_prefix("cargo:rustc-link-lib=") {
                Some(name) if is_tesseract_lib(name) => tesseract = Some(name),
                _ => println!("{}", line),
            }
        }
        let tesseract = tesseract.unwrap_or_else(|| {
            panic!(
                "The vcpkg port tesseract for {} has no tesseract library among {:?}",
                triplet, library.found_names
            )
        });
        link_tesseract(tesseract, library.is_static);
        for path in &library.found_libs {
            if path.file_stem().is_some_and(|stem| stem == tesseract) {
                println!("cargo:rerun-if-changed={}", path.display());
            }
        }

        if library.is_static {
            for lib in VCPKG_SYSTEM_LIBS {
                println!("cargo:rustc-link-lib={}", lib);
            }
        }
        Ok(library.include_paths)
    }

    /// pkg-config for an MSVC target. The `pkg-config` crate would print the
    /// link directives itself, but the Tesseract library is linked with the
    /// kind that `link_tesseract` gives it.
    fn link_pkg_config_msvc() -> Result<Vec<PathBuf>, pkg_config::Error> {
        // The variables by which the `pkg-config` crate decides whether to
        // ask for static libraries, in its order of precedence.
        let vars = [
            "TESSERACT_STATIC",
            "TESSERACT_DYNAMIC",
            "PKG_CONFIG_ALL_STATIC",
            "PKG_CONFIG_ALL_DYNAMIC",
        ];
        for var in vars {
            println!("cargo:rerun-if-env-changed={}", var);
        }
        let statik = vars
            .iter()
            .find(|var| env::var_os(var).is_some())
            .is_some_and(|var| var.ends_with("_STATIC"));

        let library = pkg_config::Config::new()
            .statik(statik)
            .cargo_metadata(false)
            .probe("tesseract")?;
        for path in &library.link_paths {
            println!("cargo:rustc-link-search=native={}", path.display());
        }
        for name in &library.libs {
            if is_tesseract_lib(name) {
                link_tesseract(name, statik);
            } else {
                println!("cargo:rustc-link-lib={}", name);
            }
        }
        Ok(library.include_paths)
    }

    /// Whether `name` is the Tesseract library: `tesseract`, or `tesseract55`
    /// as an MSVC build of Tesseract 5.5 calls it.
    fn is_tesseract_lib(name: &str) -> bool {
        name.strip_prefix("tesseract")
            .is_some_and(|version| version.chars().all(|c| c.is_ascii_digit()))
    }

    /// Link the Tesseract library called `name`, as a static library or as
    /// the import library of a DLL. Only the shim refers to it.
    fn link_tesseract(name: &str, statik: bool) {
        let kind = if statik { "static" } else { "dylib" };
        println!("cargo:rustc-link-lib={}={}", kind, name);
    }

    /// Triplets for which the vcpkg tree at `VCPKG_ROOT` has a Tesseract
    /// library. Only used to explain a failed lookup.
    fn installed_triplets() -> Vec<String> {
        let Some(root) = env::var_os("VCPKG_ROOT") else {
            return Vec::new();
        };
        let Ok(entries) = fs::read_dir(Path::new(&root).join("installed")) else {
            return Vec::new();
        };
        let mut triplets: Vec<String> = entries
            .flatten()
            .filter(|entry| has_tesseract_lib(&entry.path().join("lib")))
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        triplets.sort();
        triplets
    }

    fn has_tesseract_lib(lib_dir: &Path) -> bool {
        let Ok(entries) = fs::read_dir(lib_dir) else {
            return false;
        };
        entries.flatten().any(|entry| {
            let path = entry.path();
            path.extension().is_some_and(|extension| extension == "lib")
                && path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .is_some_and(is_tesseract_lib)
        })
    }
}

fn main() {
    // docs.rs has no network access and only runs rustdoc, which does not
    // link. Nothing native is needed there.
    println!("cargo:rerun-if-env-changed=DOCS_RS");
    if std::env::var_os("DOCS_RS").is_some() {
        return;
    }

    // default_tessdata_dir() in the library appends this name to the cache
    // directory. Only the name is compiled in, not a path of this machine.
    println!(
        "cargo:rustc-env=TESSERACT_RS_TESSDATA_DIR={}",
        tessdata_variant().dir_name()
    );

    // The library has nothing to bind to without one of the two.
    #[cfg(not(any(feature = "bundled", feature = "use-system-tesseract")))]
    panic!(
        "tesseract-rs needs the `bundled` feature, which compiles Tesseract, or the \
         `use-system-tesseract` feature, which links an installed one. The default \
         feature `build-tesseract` is `bundled` together with `download`."
    );

    // In front of the directives for Tesseract, which the next steps print.
    #[cfg(any(feature = "bundled", feature = "use-system-tesseract"))]
    link_shim();

    #[cfg(feature = "use-system-tesseract")]
    {
        let include_dirs = system_tesseract::link_system_tesseract();
        // With the headers of the Tesseract that was found, whichever way,
        // and the language standard they need.
        let standard = if target_cfg("ENV") == "msvc" {
            "/std:c++17"
        } else {
            "-std=c++17"
        };
        build_shim(&include_dirs, &[standard.to_string()]);
    }

    #[cfg(all(feature = "bundled", not(feature = "use-system-tesseract")))]
    build_tesseract::build();

    #[cfg(feature = "embed-tessdata")]
    {
        let languages = embed_languages();

        // The bundled build only fetches the languages it was asked to
        // download, and system mode fetches nothing, so make sure everything
        // that was requested for embedding is present.
        build_tesseract::download_tessdata(&languages);

        generate_embedded_tessdata(&languages);
    }
}

/// Languages to embed, taken from `TESSERACT_EMBED_LANGUAGES` (comma
/// separated). Falls back to the languages the build downloads when the
/// variable is unset or empty.
#[cfg(feature = "embed-tessdata")]
fn embed_languages() -> Vec<String> {
    let languages = build_tesseract::languages_from_env("TESSERACT_EMBED_LANGUAGES");
    if languages.is_empty() {
        build_tesseract::tessdata_languages()
    } else {
        languages
    }
}

#[cfg(feature = "embed-tessdata")]
fn generate_embedded_tessdata(languages: &[String]) {
    use std::fs;
    use std::path::Path;

    let out_dir = std::env::var("OUT_DIR").unwrap();
    let tessdata_dir = build_tesseract::tessdata_dir();

    let mut embedded_code = String::new();
    embedded_code.push_str("// Auto-generated embedded tessdata\n");
    embedded_code.push_str("use std::collections::HashMap;\n\n");
    embedded_code.push_str("pub struct EmbeddedTessdata {\n");
    embedded_code.push_str("    data: HashMap<&'static str, &'static [u8]>,\n");
    embedded_code.push_str("}\n\n");
    embedded_code.push_str("impl EmbeddedTessdata {\n");
    embedded_code.push_str("    pub fn new() -> Self {\n");
    embedded_code.push_str("        let mut data = HashMap::new();\n");

    for lang in languages {
        let traineddata_file = tessdata_dir.join(format!("{}.traineddata", lang));

        // download_tessdata() has fetched everything that was missing, unless
        // it was told not to.
        if !traineddata_file.exists() {
            panic!(
                "{} is missing and TESSERACT_RS_SKIP_TESSDATA keeps the build from downloading it",
                traineddata_file.display()
            );
        }

        // Copy the file to OUT_DIR so include_bytes! can find it
        let dest = Path::new(&out_dir).join(format!("{}.traineddata", lang));
        fs::copy(&traineddata_file, &dest).unwrap_or_else(|e| {
            panic!(
                "Failed to copy {} to {}: {}",
                traineddata_file.display(),
                dest.display(),
                e
            )
        });

        embedded_code.push_str(&format!(
            "        data.insert(\"{}\", include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{}.traineddata\")) as &'static [u8]);\n",
            lang, lang
        ));
    }

    embedded_code.push_str("        Self { data }\n");
    embedded_code.push_str("    }\n\n");
    embedded_code.push_str("    pub fn get(&self, language: &str) -> Option<&'static [u8]> {\n");
    embedded_code.push_str("        self.data.get(language).copied()\n");
    embedded_code.push_str("    }\n\n");
    embedded_code.push_str("    pub fn available_languages(&self) -> Vec<&'static str> {\n");
    embedded_code.push_str("        self.data.keys().copied().collect()\n");
    embedded_code.push_str("    }\n");
    embedded_code.push_str("}\n\n");
    embedded_code.push_str("pub static EMBEDDED_TESSDATA: std::sync::LazyLock<EmbeddedTessdata> = std::sync::LazyLock::new(EmbeddedTessdata::new);\n");

    let embedded_file = Path::new(&out_dir).join("embedded_tessdata.rs");
    fs::write(&embedded_file, embedded_code).expect("Failed to write embedded tessdata file");

    println!("cargo:rerun-if-changed={}", tessdata_dir.display());
}
