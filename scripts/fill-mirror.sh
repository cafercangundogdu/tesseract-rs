#!/bin/bash
#
# Fills a directory with the files the build downloads, in the layout
# TESSERACT_RS_MIRROR expects:
#
#   <directory>/leptonica-<version>.zip
#   <directory>/tesseract-<version>.zip
#   <directory>/<tessdata_best, tessdata_fast or tessdata>/<lang>.traineddata
#
#   scripts/fill-mirror.sh /srv/www/tesseract-rs
#
# The versions and commits are the ones in build.rs and
# build/tessdata_checksums.rs. TESSERACT_RS_TESSDATA_LANGUAGES and
# TESSERACT_RS_TESSDATA_VARIANT select the traineddata as they do for a build:
# eng and tur of tessdata_best when they are not set. Run it once per variant.
#
# Files that are already there are kept. Every file is checked against the
# pinned checksums. For the sources that needs python3.

set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
table="$root/build/tessdata_checksums.rs"
dest=${1:?usage: scripts/fill-mirror.sh <directory>}

if command -v sha256sum > /dev/null; then
    sha256=(sha256sum)
else
    sha256=(shasum -a 256)
fi

# The value of a string constant in a Rust file.
constant() {
    sed -n "s/.*const $1: &str = \"\\(.*\\)\";/\\1/p" "$2"
}

download() {
    if [ ! -f "$2" ]; then
        curl -fsSL -o "$2.part" "$1"
        mv "$2.part" "$2"
    fi
}

mkdir -p "$dest"

for name in LEPTONICA TESSERACT; do
    version=$(constant "${name}_VERSION" "$root/build.rs")
    repository=$(constant "${name}_REPOSITORY" "$root/build.rs")
    file="$dest/$(echo "$name" | tr '[:upper:]' '[:lower:]')-$version.zip"
    download "https://github.com/$repository/archive/refs/tags/$version.zip" "$file"
    digest=$(python3 "$root/scripts/source-digest.py" "$file" | cut -d ' ' -f 1)
    if ! grep -qF "\"$digest\"" "$root/build.rs"; then
        echo "$file does not have the digest that build.rs pins" >&2
        exit 1
    fi
    echo "$file"
done

case "${TESSERACT_RS_TESSDATA_VARIANT:-best}" in
    best) repository=tessdata_best prefix=TESSDATA_BEST ;;
    fast) repository=tessdata_fast prefix=TESSDATA_FAST ;;
    standard) repository=tessdata prefix=TESSDATA ;;
    *)
        echo "TESSERACT_RS_TESSDATA_VARIANT has to be best, fast or standard" >&2
        exit 1
        ;;
esac
commit=$(constant "${prefix}_COMMIT" "$table")
languages=${TESSERACT_RS_TESSDATA_LANGUAGES:-eng,tur}

mkdir -p "$dest/$repository"
for lang in ${languages//,/ }; do
    file="$dest/$repository/$lang.traineddata"
    download "https://raw.githubusercontent.com/tesseract-ocr/$repository/$commit/$lang.traineddata" "$file"
    hash=$("${sha256[@]}" < "$file" | cut -d ' ' -f 1)
    # The entry has to be in the part of the table that belongs to the variant.
    if ! awk -v start="pub(crate) const ${prefix}_SHA256" -v entry="    (\"$lang\", \"$hash\")," '
        index($0, start) == 1 { inside = 1 }
        inside && $0 == "];" { inside = 0 }
        inside && $0 == entry { found = 1 }
        END { exit !found }
    ' "$table"; then
        echo "$file does not have the SHA-256 that $table lists" >&2
        exit 1
    fi
    echo "$file"
done
