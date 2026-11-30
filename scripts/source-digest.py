#!/usr/bin/env python3
"""Print the digest build.rs pins the Leptonica and Tesseract sources to.

    scripts/source-digest.py                    # the versions named in build.rs
    scripts/source-digest.py tesseract.zip      # a zip archive
    scripts/source-digest.py path/to/tesseract  # an unpacked archive

Without arguments the archives of the versions in build.rs are downloaded.
After changing a version there, run this and paste the digest next to it.

The digest is the SHA-256 of a list with one line per file:

    <SHA-256 of the file contents, in hex>  <path>\\n

with two spaces in between. The path is relative to the top-level directory
of the archive and uses "/". The lines are sorted by the bytes of the path.
Directories, permissions, timestamps, the compression, the order of the
entries and the name of the top-level directory are not part of it, so it
stays the same when GitHub generates the archive anew. A symbolic link counts
as a file that contains its target, which is how a zip archive stores it.
"""

import hashlib
import os
import re
import sys
import tempfile
import urllib.request
import zipfile


def file_digest(stream):
    digest = hashlib.sha256()
    for block in iter(lambda: stream.read(1 << 16), b""):
        digest.update(block)
    return digest.hexdigest()


def tree_digest(files):
    """`files` holds (path, SHA-256 of the contents) pairs."""
    digest = hashlib.sha256()
    for path, content in sorted((path.encode(), content) for path, content in files):
        if b"\n" in path:
            sys.exit(f"{path!r}: a path with a line feed has no digest")
        digest.update(content.encode() + b"  " + path + b"\n")
    return digest.hexdigest()


def zip_digest(archive):
    files = []
    with zipfile.ZipFile(archive) as source:
        for entry in source.infolist():
            # The first component is the top-level directory.
            path = "/".join(entry.filename.split("/")[1:])
            if entry.is_dir() or not path:
                continue
            with source.open(entry) as stream:
                files.append((path, file_digest(stream)))
    return tree_digest(files)


def directory_digest(root):
    files = []
    for directory, subdirectories, names in os.walk(root):
        for name in list(subdirectories) + names:
            full = os.path.join(directory, name)
            path = os.path.relpath(full, root).replace(os.sep, "/")
            if os.path.islink(full):
                files.append((path, hashlib.sha256(os.readlink(full).encode()).hexdigest()))
            elif os.path.isfile(full):
                with open(full, "rb") as stream:
                    files.append((path, file_digest(stream)))
    return tree_digest(files)


def pinned_sources():
    """(name, version, repository) of the sources in build.rs."""
    build_rs = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "build.rs")
    with open(build_rs, encoding="utf-8") as source:
        text = source.read()
    for name in ("LEPTONICA", "TESSERACT"):
        version = re.search(rf'const {name}_VERSION: &str = "([^"]+)";', text)
        repository = re.search(rf'const {name}_REPOSITORY: &str = "([^"]+)";', text)
        if not version or not repository:
            sys.exit(f"No version or repository for {name} in build.rs")
        yield name, version.group(1), repository.group(1)


def main():
    if len(sys.argv) > 1:
        for path in sys.argv[1:]:
            digest = directory_digest(path) if os.path.isdir(path) else zip_digest(path)
            print(f"{digest}  {path}")
        return

    for name, version, repository in pinned_sources():
        url = f"https://github.com/{repository}/archive/refs/tags/{version}.zip"
        with tempfile.TemporaryFile() as archive:
            with urllib.request.urlopen(url) as response:
                for block in iter(lambda: response.read(1 << 16), b""):
                    archive.write(block)
            print(f"{name}_SHA256 for {version}: {zip_digest(archive)}")


if __name__ == "__main__":
    main()
