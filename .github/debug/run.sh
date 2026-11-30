#!/bin/sh
# Temporary: looks for the cause of init() failures on FreeBSD. Not for master.
#
# Runs inside the FreeBSD VM, from the repository root. Builds the test
# binaries once, runs them in loops and keeps what failing runs leave behind
# in debug-out/, which the workflow uploads.
#
# PHASES selects what runs, as "name:argument" words. See the case statement
# at the end for the names.

set -u

repo=$(pwd)
debug="$repo/.github/debug"
out="$repo/debug-out"
work=${WORK:-/tmp/freebsd-init}
rm -rf "$out" "$work"
mkdir -p "$out" "$work"

export RUSTC_WRAPPER=""
export CARGO_INCREMENTAL=0
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-/root/target}
export RUST_BACKTRACE=1

tessdata=${TESSDATA:-/root/.tesseract-rs/tessdata}
keep=${KEEP:-6}
# A run that takes longer than this is stuck.
run_limit=${RUN_LIMIT:-40}

section() {
    echo
    echo "=== $* ==="
}

note() {
    echo "$*"
    echo "$*" >> "$out/summary.txt"
}

section system
freebsd-version -kru
uname -a
sysctl hw.ncpu hw.physmem hw.model kern.vm_guest kern.hz kern.maxfiles kern.maxfilesperproc \
    kern.timecounter.hardware kern.sched.name vm.overcommit kern.elf64.aslr.enable
mount
df -h / /tmp
swapinfo
limits
rustc --version
cc --version
ls -l /lib/libthr.so.3 /lib/libc.so.7
sha256 /lib/libthr.so.3 /lib/libc.so.7

section build
cargo test --no-run > "$work/build.log" 2>&1
build_status=$?
tail -n 25 "$work/build.log"

# bin_in <target directory> <test name>
bin_in() {
    find "$1/debug/deps" -type f -perm -u+x -name "$2-*" ! -name '*.*' | head -n 1
}

bin() {
    bin_in "$CARGO_TARGET_DIR" "$1"
}

storm=$(bin init_storm)
if [ "$build_status" -ne 0 ] || [ -z "$storm" ]; then
    echo "the build failed (status $build_status)"
    tail -n 200 "$work/build.log"
    exit 1
fi
real_bins="$(bin integration_test) $(bin test_e2e) $(bin test_iterators) $(bin test_renderer) $(bin test_api)"
concinit=$(bin test_concurrent_init)
echo "storm: $storm"
echo "real: $real_bins"
echo "concurrent init: $concinit"
"$storm" --nocapture version > "$work/version.txt" 2>&1
grep -E 'TESSERACT-VERSION|TESSDATA-DIR' "$work/version.txt"
# Where the tests look for traineddata. It depends on the model variant.
if [ -z "${TESSDATA:-}" ]; then
    tessdata=$(sed -n 's/^TESSDATA-DIR //p' "$work/version.txt")
fi

ls -l "$tessdata"
sha256 "$tessdata"/*.traineddata
stat -f '%N: blksize %k, blocks %b, size %z, inode %i' "$tessdata"/*.traineddata

c++ -std=c++17 -O2 -pthread -o "$work/loadfile" "$debug/loadfile.cpp" || echo "loadfile did not build"
cc -O2 -pthread -o "$work/spinrace" "$debug/spinrace.c" || echo "spinrace did not build"
cc -O2 -pthread -o "$work/fopenrace" "$debug/fopenrace.c" || echo "fopenrace did not build"
cc -shared -fPIC -O2 -o "$work/shim.so" "$debug/shim.c" -lexecinfo -lpthread || echo "shim did not build"

dmesg > "$work/dmesg.before"

# Looks for test processes that have been running for a while and records
# where their threads are, before the time limit of the loop kills them.
watch_stuck() {
    while :; do
        sleep 3
        ps -ax -o pid= -o etimes= -o comm= | while read -r w_pid w_seconds w_comm; do
            case $w_comm in
            init_storm-* | loadfile | integration_test-* | test_*) ;;
            *) continue ;;
            esac
            [ "$w_seconds" -ge 12 ] || continue
            [ -f "$out/stuck-$w_pid.txt" ] && continue
            {
                echo "pid $w_pid ($w_comm) has been running for $w_seconds s"
                procstat -t "$w_pid"
                procstat -kk "$w_pid"
                lldb -b -p "$w_pid" -o "thread backtrace all" 2>&1 | head -n 300
            } > "$out/stuck-$w_pid.txt" 2>&1
        done
    done
}
watch_stuck &
watcher=$!

# An init() failure on a file that is there, as opposed to the tests that
# ask for files that are not.
init_failed() {
    grep -E -q "Error opening data file $tessdata/(eng|tur)\.traineddata" "$1"
}

# loop <label> <seconds> <mode> <command...>
#
# Runs the command again and again for the given time. Modes: plain, shim
# (with the LD_PRELOAD library), ktrace (system calls of every run are
# recorded and kept when the run fails).
loop() {
    l_label=$1
    # TIME_DIVISOR shortens every loop, for trying the script out.
    l_seconds=$(($2 / ${TIME_DIVISOR:-1}))
    l_mode=$3
    shift 3
    l_runs=0
    l_failed=0
    l_init_failures=0
    l_stuck=0
    l_kept=0
    l_log="$work/run.log"
    export SPINRACE_LOG="$out/spinrace-$l_label.txt"
    l_end=$(($(date +%s) + l_seconds))
    while [ "$(date +%s)" -lt "$l_end" ]; do
        l_runs=$((l_runs + 1))
        case $l_mode in
        plain)
            timeout "$run_limit" "$@" > "$l_log" 2>&1
            l_status=$?
            ;;
        shim)
            SHIM_LOG="$work/shim.log" LD_PRELOAD="$work/shim.so" timeout "$run_limit" "$@" > "$l_log" 2>&1
            l_status=$?
            ;;
        ktrace)
            rm -f "$work/kt.out"
            timeout "$run_limit" ktrace -i -t cnst -f "$work/kt.out" "$@" > "$l_log" 2>&1
            l_status=$?
            ;;
        esac
        l_bad=0
        if init_failed "$l_log"; then
            l_init_failures=$((l_init_failures + 1))
            l_bad=1
        fi
        if [ "$l_status" -ne 0 ]; then
            l_failed=$((l_failed + 1))
            l_bad=1
        fi
        if [ "$l_status" -eq 124 ] || [ "$l_status" -eq 3 ]; then
            l_stuck=$((l_stuck + 1))
        fi
        if [ "$l_bad" -eq 1 ] && [ "$l_kept" -lt "$keep" ]; then
            l_kept=$((l_kept + 1))
            l_name="$l_label-$l_runs"
            cp "$l_log" "$out/$l_name.log"
            echo "--- $l_name (exit $l_status)"
            grep -E -n 'STORM-FAIL|LOADFILE-|SPINRACE|FOPENRACE|^SHIM|panicked at' "$l_log" | head -n 12
            grep -E -n 'Error opening data file|FAILED' "$l_log" | head -n 6
            if [ "$l_mode" = ktrace ]; then
                kdump -H -E -f "$work/kt.out" > "$work/kt.kdump"
                gzip -c "$work/kt.kdump" > "$out/$l_name.kdump.gz"
                echo "--- system calls that returned an error, and signals:"
                grep -E -n ' errno | PSIG ' "$work/kt.kdump" | grep -v 'errno 2 No such file' | head -n 20
            fi
        fi
    done
    note "RESULT $l_label mode=$l_mode runs=$l_runs failed=$l_failed init_failures=$l_init_failures stuck=$l_stuck"
}

# Runs each of the real test binaries in turn; each gets its own result line.
# The words in real_prefix go before the command (env VAR=value).
real_prefix=""
loop_real() {
    r_label=$1
    r_seconds=$2
    r_mode=$3
    shift 3
    r_count=0
    for r_binary in $real_bins; do
        r_count=$((r_count + 1))
    done
    r_each=$((r_seconds / r_count))
    for r_binary in $real_bins; do
        r_name=$(basename "$r_binary" | sed 's/-[0-9a-f]*$//')
        # shellcheck disable=SC2086
        loop "$r_label-$r_name" "$r_each" "$r_mode" $real_prefix "$r_binary" "$@"
    done
}

# The same test binary with Tesseract 5.5.2, in a target directory of its own.
storm552=""
build_552() {
    fetch -q -o /root/tesseract-5.5.2.zip \
        https://github.com/tesseract-ocr/tesseract/archive/refs/tags/5.5.2.zip || return 1
    TESSERACT_RS_TESSERACT_SRC=/root/tesseract-5.5.2.zip CARGO_TARGET_DIR=/root/target-552 \
        cargo test --no-run --test init_storm > "$work/build-552.log" 2>&1
    b_status=$?
    tail -n 12 "$work/build-552.log"
    storm552=$(bin_in /root/target-552 init_storm)
    if [ "$b_status" -ne 0 ] || [ -z "$storm552" ]; then
        echo "the build with 5.5.2 failed (status $b_status)"
        tail -n 80 "$work/build-552.log"
        storm552=""
        return 1
    fi
    echo "storm with 5.5.2: $storm552"
    "$storm552" --nocapture version 2>&1 | grep TESSERACT-VERSION
}

# libthr from the release sources in three variants, each in an object
# directory of its own: as it is (orig), with the two statements of
# init_spinlock() swapped (reorder), and with thr_extra stored and loaded
# through the atomic operations (atomic).
libthr_variants=""
build_libthr_variant() {
    v_name=$1
    v_obj=/root/obj-$v_name
    mkdir -p "$v_obj" "/root/libthr-$v_name"
    (cd /usr/src/lib/libthr && env MAKEOBJDIRPREFIX="$v_obj" make -j4 MK_TESTS=no MK_MAN=no \
        > "$out/libthr-$v_name.log" 2>&1) || {
        echo "libthr ($v_name) did not build"
        tail -n 30 "$out/libthr-$v_name.log"
        return 1
    }
    # The unstripped library: what the linker wrote, not a copy made from it.
    v_full=$(find "$v_obj" -name 'libthr.so.3.full' | head -n 1)
    if [ -z "$v_full" ]; then
        echo "libthr ($v_name): no libthr.so.3.full"
        return 1
    fi
    cp "$v_full" "/root/libthr-$v_name/libthr.so.3" || return 1
    cp "$(dirname "$v_full")/thr_spinlock.pico" "$work/thr_spinlock-$v_name.pico"
    objdump -d --no-show-raw-insn --disassemble-symbols=__thr_spinlock,init_spinlock "$v_full" \
        > "$out/libthr-$v_name.asm" 2>&1
    sha256 "/root/libthr-$v_name/libthr.so.3" "$work/thr_spinlock-$v_name.pico"
    env LD_LIBRARY_PATH="/root/libthr-$v_name" ldd "$work/spinrace" | grep thr
    libthr_variants="$libthr_variants $v_name"
}

build_libthr() {
    release=$(freebsd-version -u | sed 's/-p[0-9]*$//')
    fetch -q -o /root/src.txz "https://download.freebsd.org/releases/amd64/amd64/$release/src.txz" || return 1
    tar -xf /root/src.txz -C / || return 1
    spin_src=/usr/src/lib/libthr/thread/thr_spinlock.c
    cp "$spin_src" "$work/thr_spinlock.c.orig"
    build_libthr_variant orig || return 1

    (cd /usr/src && patch -p1 < "$debug/libthr-spinlock.patch") || return 1
    grep -n 'thr_extra' "$spin_src"
    build_libthr_variant reorder
    echo "--- orig and reorder, compiled:"
    diff "$out/libthr-orig.asm" "$out/libthr-reorder.asm" | head -n 40

    cp "$work/thr_spinlock.c.orig" "$spin_src"
    (cd /usr/src && patch -p1 < "$debug/libthr-spinlock-atomic.patch") || return 0
    grep -n 'thr_extra' "$spin_src"
    build_libthr_variant atomic
    echo "--- orig and atomic, compiled:"
    diff "$out/libthr-orig.asm" "$out/libthr-atomic.asm" | head -n 60
    echo "--- init_spinlock as shipped:"
    grep -n -B12 -A6 '_thr_umutex_init' "$out/libthr-orig.asm" | head -n 60
    return 0
}

# Phases are "name:argument" words. For a loop the argument is its time in
# seconds, for the phases that alternate between variants it is the number of
# repetitions. "ctx:<label>" adds a label to the result lines that follow.
tag=""
eng="$tessdata/eng.traineddata"
for phase in ${PHASES:-}; do
    p_name=${phase%%:*}
    p_arg=${phase#*:}
    section "phase $p_name $p_arg"
    case $p_name in
    ctx)
        tag=""
        if [ "$p_arg" != none ]; then
            tag="-$p_arg"
        fi
        ;;
    real) loop_real "real$tag" "$p_arg" plain ;;
    real1) loop_real "real1$tag" "$p_arg" plain --test-threads=1 ;;
    real-shim) loop_real "real-shim$tag" "$p_arg" shim ;;
    real-ktrace) loop_real "real-ktrace$tag" "$p_arg" ktrace ;;
    storm) loop "storm$tag" "$p_arg" plain "$storm" storm_ ;;
    storm-shim) loop "storm-shim$tag" "$p_arg" shim "$storm" storm_ ;;
    barrier) loop "barrier$tag" "$p_arg" plain "$storm" barrier_storm ;;
    barrier-ktrace) loop "barrier-ktrace$tag" "$p_arg" ktrace "$storm" barrier_storm ;;
    loadfile) loop "loadfile$tag" "$p_arg" plain "$work/loadfile" "$eng" 4 1 ;;
    loadfile8) loop "loadfile8$tag" "$p_arg" plain "$work/loadfile" "$eng" 8 3 ;;
    loadfile8-ktrace) loop "loadfile8-ktrace$tag" "$p_arg" ktrace "$work/loadfile" "$eng" 8 3 ;;
    spin)
        # The locks themselves, without stdio.
        loop "spin4$tag" "$p_arg" plain "$work/spinrace" 4
        ;;
    fopenrace)
        # Eight threads that call fopen() at once and close nothing.
        loop "fopenrace$tag" "$p_arg" plain "$work/fopenrace"
        ;;
    realcheck)
        # The real test binaries, with the crate taking stdio's lock first
        # and without.
        i=0
        while [ "$i" -lt "$p_arg" ]; do
            i=$((i + 1))
            real_prefix=""
            loop_real "real-fix$tag" 150 plain
            real_prefix="env TESSERACT_RS_DEBUG_NO_STDIO_LOCK=1"
            loop_real "real-nofix$tag" 150 plain
            real_prefix=""
        done
        ;;
    lfwarm)
        # The loader, with and without an fopen() before the threads start.
        i=0
        while [ "$i" -lt "$p_arg" ]; do
            i=$((i + 1))
            loop "loadfile8$tag" 60 plain "$work/loadfile" "$eng" 8 3
            loop "loadfile8-warm$tag" 60 plain "$work/loadfile" "$eng" 8 3 warm
        done
        ;;
    versions)
        # Tesseract 5.5.5 and 5.5.2 in turn, both without the change to
        # TesseractAPI::new().
        build_552
        i=0
        while [ "$i" -lt "$p_arg" ]; do
            i=$((i + 1))
            loop "storm4-555$tag" 90 plain env TESSERACT_RS_DEBUG_NO_STDIO_LOCK=1 "$storm" storm_00 storm_01 storm_02 storm_03
            if [ -n "$storm552" ]; then
                loop "storm4-552$tag" 90 plain env TESSERACT_RS_DEBUG_NO_STDIO_LOCK=1 "$storm552" storm_00 storm_01 storm_02 storm_03
            fi
            loop "barrier-555$tag" 45 plain env TESSERACT_RS_DEBUG_NO_STDIO_LOCK=1 "$storm" barrier_storm
            if [ -n "$storm552" ]; then
                loop "barrier-552$tag" 45 plain env TESSERACT_RS_DEBUG_NO_STDIO_LOCK=1 "$storm552" barrier_storm
            fi
        done
        ;;
    fixcheck)
        # The crate takes stdio's lock before Tesseract does. The variable
        # switches that off.
        i=0
        while [ "$i" -lt "$p_arg" ]; do
            i=$((i + 1))
            loop "barrier-fix$tag" 45 plain "$storm" barrier_storm
            loop "barrier-nofix$tag" 45 plain env TESSERACT_RS_DEBUG_NO_STDIO_LOCK=1 "$storm" barrier_storm
            loop "storm4-fix$tag" 60 plain "$storm" storm_00 storm_01 storm_02 storm_03
            loop "storm4-nofix$tag" 60 plain env TESSERACT_RS_DEBUG_NO_STDIO_LOCK=1 "$storm" storm_00 storm_01 storm_02 storm_03
            if [ -n "$concinit" ]; then
                # The test that comes with the fix.
                loop "concinit-fix$tag" 45 plain "$concinit"
                loop "concinit-nofix$tag" 45 plain env TESSERACT_RS_DEBUG_NO_STDIO_LOCK=1 "$concinit"
            fi
        done
        ;;
    hang)
        # Without the change in TesseractAPI::new(), to catch a run that gets
        # stuck. watch_stuck records where its threads are.
        which lldb procstat
        i=0
        while [ "$i" -lt "$p_arg" ]; do
            i=$((i + 1))
            loop "barrier-nofix$tag" 100 plain env TESSERACT_RS_DEBUG_NO_STDIO_LOCK=1 "$storm" barrier_storm
            loop "storm4-nofix$tag" 150 plain env TESSERACT_RS_DEBUG_NO_STDIO_LOCK=1 "$storm" storm_00 storm_01 storm_02 storm_03
            loop "barrier16-nofix$tag" 100 plain env STORM_THREADS=16 TESSERACT_RS_DEBUG_NO_STDIO_LOCK=1 "$storm" barrier_storm
        done
        ;;
    libthr)
        if build_libthr; then
            i=0
            while [ "$i" -lt "$p_arg" ]; do
                i=$((i + 1))
                for variant in $libthr_variants; do
                    loop "loadfile8-libthr-$variant$tag" 30 plain env LD_LIBRARY_PATH="/root/libthr-$variant" "$work/loadfile" "$eng" 8 3
                    loop "spin4-libthr-$variant$tag" 20 plain env LD_LIBRARY_PATH="/root/libthr-$variant" "$work/spinrace" 4
                    loop "fopenrace-libthr-$variant$tag" 20 plain env LD_LIBRARY_PATH="/root/libthr-$variant" "$work/fopenrace"
                done
            done
        else
            note "libthr was not built"
        fi
        ;;
    *) echo "unknown phase $p_name" ;;
    esac
done

kill "$watcher" 2> /dev/null
wait "$watcher" 2> /dev/null

section "after the loops"
for stuck_file in "$out"/stuck-*.txt; do
    [ -f "$stuck_file" ] || continue
    echo "--- $stuck_file"
    head -n 260 "$stuck_file"
done
dmesg > "$work/dmesg.after"
diff "$work/dmesg.before" "$work/dmesg.after" && echo "no new kernel messages"
if [ -f "$work/shim.log" ]; then
    cp "$work/shim.log" "$out/shim.log"
    echo "shim.log: $(wc -l < "$work/shim.log") lines, without the files that are not there:"
    grep -v 'No such file or directory' "$work/shim.log" | head -n 40
fi
for spin_log in "$out"/spinrace-*.txt; do
    [ -f "$spin_log" ] || continue
    note "$(awk -v name="$(basename "$spin_log" .txt)" '
        {
            runs++
            for (i = 1; i <= NF; i++) {
                split($i, kv, "=")
                if (kv[1] == "first_lock_violations") { a += kv[2]; if (kv[2] > 0) ra++ }
                if (kv[1] == "first_use_violations") { b += kv[2]; if (kv[2] > 0) rb++ }
                if (kv[1] == "later_violations") { c += kv[2]; if (kv[2] > 0) rc++ }
            }
            if ($0 ~ /STUCK/) stuck++
        }
        END {
            printf "%s: runs=%d, violations at the first use of the first lock: %d in %d runs, of the other locks: %d in %d runs, at later uses: %d in %d runs, stuck=%d", name, runs, a, ra, b, rb, c, rc, stuck
        }' "$spin_log")"
done
section summary
cat "$out/summary.txt"
ls -l "$out" | head -n 80
exit 0
