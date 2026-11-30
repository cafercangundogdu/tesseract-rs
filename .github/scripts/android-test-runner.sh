#!/bin/sh
# Runner for `cargo test --target <Android target>`: cargo calls it with a
# test binary and its arguments. The binary is copied to the device or
# emulator behind adb and runs there.
#
# cargo starts tests in the package directory, and some tests open files
# relative to it. The runner changes to the same path on the device, so that
# path has to exist there, with the files the tests read.
#
#   DEVICE_DIR               directory on the device for the binaries. It has
#                            to contain libc++_shared.so and a directory tmp.
#   TESSERACT_RS_CACHE_DIR   passed on, so that default_tessdata_dir() names
#                            the tessdata directory on the device.
set -eu

binary=$1
shift
# Doctests run in parallel and are all called rust_out.
remote="$DEVICE_DIR/$(basename "$binary").$$"
output=$(mktemp)

adb push "$binary" "$remote" > /dev/null
# Before Android 7 adb does not report the exit status of the command, so it
# is printed as the last line and read from there.
adb shell "cd '$PWD' && \
  LD_LIBRARY_PATH='$DEVICE_DIR' \
  TMPDIR='$DEVICE_DIR/tmp' \
  TESSERACT_RS_CACHE_DIR='$TESSERACT_RS_CACHE_DIR' \
  '$remote' $*; echo \"exit status \$?\"" | tee "$output"
adb shell rm -f "$remote"

status=$(tail -n 1 "$output" | tr -d '\r' | sed -n 's/^exit status \([0-9]*\)$/\1/p')
rm -f "$output"
exit "${status:-1}"
