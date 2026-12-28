#!/usr/bin/env bash
# Installer smoke test: runs site/install.sh against a stub curl and checks
# which release it asks for. The stub fails every download, so nothing is
# ever installed.
#
# Requires: node (for scripts/site/build.mjs).
# Run: ./tests/install_smoke.sh
#
# Exit code 0 = all checks passed, 1 = a check failed.

# shellcheck disable=SC2329 # helpers run through expect and the EXIT trap
set -euo pipefail
cd "$(dirname "$0")/.."

if ! command -v node >/dev/null 2>&1; then
    printf "node not found. Install it to run the installer smoke test.\n"
    exit 1
fi

# Fixture versions. Neither has to exist on GitHub, since curl is stubbed.
RELEASE_VERSION="9.8.7"
PINNED_VERSION="1.2.3"
SOURCE="site/install.sh"
# What the sha256sum stub and the checksum file of the test both say.
FAKE_SUM="0123abcd"
# The hint the installer ends with, for a glibc and for a musl system.
UPDATE_HINT_GLIBC="To update later, run: purple update"
UPDATE_HINT_MUSL="To update later, run this installer again"
GENERATED="site/worker.generated.ts"
DOWNLOAD_PREFIX="https://github.com/erickochen/purple/releases/download/"

work="$(mktemp -d)"
mkdir -p "$work/bin" "$work/home"
# Put back any preview build that was there before the test.
[ -f "$GENERATED" ] && cp -p "$GENERATED" "$work/generated.bak"
cleanup() {
    if [ -f "$work/generated.bak" ]; then
        cp -p "$work/generated.bak" "$GENERATED"
    else
        rm -f "$GENERATED"
    fi
    rm -rf "$work"
}
trap cleanup EXIT

# Stub curl: record every URL, then fail the way curl -f fails on a 404.
cat > "$work/bin/curl" <<'STUB'
#!/bin/sh
for arg in "$@"; do
    case "$arg" in
        http://*|https://*) printf '%s\n' "$arg" >> "$CURL_LOG" ;;
    esac
done
exit 22
STUB
chmod +x "$work/bin/curl"

FAIL=0
STATUS=0
OUTPUT=""
URLS=""

# expect <label> <command...>: runs the command and reports ok or FAIL.
expect() {
    local label="$1"
    shift
    if "$@"; then
        printf "  ok    %s\n" "$label"
    else
        printf "  FAIL  %s\n" "$label"
        FAIL=1
    fi
}

# run_installer <script> [PURPLE_VERSION]. Sets STATUS, OUTPUT and URLS.
run_installer() {
    local vars=(PATH="$work/bin:$PATH" HOME="$work/home" CURL_LOG="$work/curl.log")
    if [ $# -ge 2 ]; then
        vars+=(PURPLE_VERSION="$2")
    fi
    : > "$work/curl.log"
    set +e
    OUTPUT="$(env -u PURPLE_VERSION "${vars[@]}" sh "$1" 2>&1)"
    STATUS=$?
    set -e
    URLS="$(cat "$work/curl.log")"
    cat "$work/curl.log" >> "$work/all-urls.log"
}

# make_linux_bin <dir>: a PATH folder that reads as a Linux system with the
# tools the installer needs before its first download, and no ldd.
make_linux_bin() {
    local tool path
    mkdir -p "$1"
    cp "$work/bin/curl" "$1/curl"
    for tool in grep tar gzip mktemp rm awk cp chmod mv mkdir; do
        path="$(command -v "$tool")"
        ln -s "$path" "$1/$tool"
    done
    cat > "$1/uname" <<'STUB'
#!/bin/sh
case "$1" in
    -m) printf '%s\n' "$FAKE_ARCH" ;;
    *)  printf 'Linux\n' ;;
esac
STUB
    cat > "$1/sha256sum" <<'STUB'
#!/bin/sh
printf '%s  %s\n' "$FAKE_SUM" "$1"
STUB
    chmod +x "$1/uname" "$1/sha256sum"
}

# add_ldd <dir>: an ldd that answers --version the way the real one does on
# a glibc system (FAKE_LIBC=glibc) or a musl system (FAKE_LIBC=musl).
add_ldd() {
    cat > "$1/ldd" <<'STUB'
#!/bin/sh
if [ "$FAKE_LIBC" = "musl" ]; then
    printf 'musl libc (x86_64)\nVersion 1.2.5\n' >&2
    exit 1
fi
printf 'ldd (GNU libc) 2.39\n'
STUB
    chmod +x "$1/ldd"
}

# add_working_curl <dir>: a curl that hands out the test archive and a
# checksum file that matches the sha256sum stub, so the install completes.
add_working_curl() {
    cat > "$1/curl" <<'STUB'
#!/bin/sh
url=""
out=""
while [ $# -gt 0 ]; do
    case "$1" in
        -o) out="$2"; shift ;;
        http://*|https://*) url="$1"; printf '%s\n' "$1" >> "$CURL_LOG" ;;
    esac
    shift
done
case "$url" in
    *.sha256) printf '%s  archive\n' "$FAKE_SUM" > "$out" ;;
    *)        cp "$FAKE_ARCHIVE" "$out" ;;
esac
STUB
    chmod +x "$1/curl"
}

# run_on_linux <bin dir> <arch> <libc> [script]. Sets STATUS, OUTPUT and URLS.
run_on_linux() {
    : > "$work/curl.log"
    set +e
    OUTPUT="$(env -i PATH="$1" HOME="$work/home" CURL_LOG="$work/curl.log" \
        FAKE_ARCH="$2" FAKE_LIBC="$3" PURPLE_VERSION="$PINNED_VERSION" \
        FAKE_SUM="$FAKE_SUM" FAKE_ARCHIVE="$work/archive.tar.gz" \
        /bin/sh "${4:-$SOURCE}" 2>&1)"
    STATUS=$?
    set -e
    URLS="$(cat "$work/curl.log")"
    cat "$work/curl.log" >> "$work/all-urls.log"
}

installed_test_copy() {
    [ "$STATUS" -eq 0 ] && [ -f "$work/prefix/bin/purple" ]
}

lacks() {
    [[ "$OUTPUT" != *"$1"* ]]
}

asked_for_target() {
    [ "$(printf '%s\n' "$URLS" | head -1)" = \
        "${DOWNLOAD_PREFIX}v$PINNED_VERSION/purple-$PINNED_VERSION-$1.tar.gz" ]
}

asked_for() {
    printf '%s\n' "$URLS" | head -1 | grep -qF "${DOWNLOAD_PREFIX}v$1/purple-$1-"
}

failed_saying() {
    [ "$STATUS" -ne 0 ] && [[ "$OUTPUT" == *"$1"* ]]
}

failed_before_download_saying() {
    [ -z "$URLS" ] && failed_saying "$1"
}

says() {
    [[ "$OUTPUT" == *"$1"* ]]
}

build_rejects() {
    ! PURPLE_RELEASE_VERSION="$1" node scripts/site/build.mjs >/dev/null 2>&1
}

never_called_api() {
    ! grep -q "api.github.com" "$work/all-urls.log"
}

only_release_downloads() {
    ! grep -v "^$DOWNLOAD_PREFIX" "$work/all-urls.log" | grep -q .
}

printf "build.mjs\n"
for bad in "" "v$RELEASE_VERSION" "9.8"; do
    expect "rejects PURPLE_RELEASE_VERSION=\"$bad\"" build_rejects "$bad"
done

cargo_version="$(grep -m1 '^version = ' Cargo.toml | sed 's/.*"\(.*\)".*/\1/')"
OUTPUT="$(env -u PURPLE_RELEASE_VERSION node scripts/site/build.mjs)"
expect "falls back to Cargo.toml ($cargo_version)" says "version $cargo_version from Cargo.toml"

PURPLE_RELEASE_VERSION="$RELEASE_VERSION" node scripts/site/build.mjs >/dev/null
# The embedded script is an escaped template literal. Find its closing
# backtick and evaluate it to get the exact text the site serves.
# shellcheck disable=SC2016 # JavaScript source, not shell
node --input-type=module -e '
import { readFileSync } from "node:fs";
const marker = "const INSTALL_SCRIPT = `";
const ts = readFileSync(process.argv[1], "utf8");
const start = ts.indexOf(marker) + marker.length;
let end = start;
while (ts[end] !== "`") end += ts[end] === "\\" ? 2 : 1;
process.stdout.write(eval("`" + ts.slice(start, end) + "`"));
' "$GENERATED" > "$work/install-built.sh"
sed "s/__VERSION__/$RELEASE_VERSION/g" "$SOURCE" > "$work/install-expected.sh"
expect "embeds the installer with only the version filled in" \
    cmp -s "$work/install-expected.sh" "$work/install-built.sh"

printf "built installer\n"
run_installer "$work/install-built.sh"
expect "downloads the built-in release v$RELEASE_VERSION" asked_for "$RELEASE_VERSION"
expect "reports the failed download" failed_saying "Failed to download v$RELEASE_VERSION"

run_installer "$work/install-built.sh" "$PINNED_VERSION"
expect "PURPLE_VERSION=$PINNED_VERSION downloads v$PINNED_VERSION" asked_for "$PINNED_VERSION"
expect "says it uses the requested version" says "Using requested version v$PINNED_VERSION"

run_installer "$work/install-built.sh" "v$PINNED_VERSION"
expect "PURPLE_VERSION=v$PINNED_VERSION downloads v$PINNED_VERSION" asked_for "$PINNED_VERSION"

run_installer "$work/install-built.sh" "latest"
expect "rejects PURPLE_VERSION=latest before any download" \
    failed_before_download_saying "Invalid PURPLE_VERSION"

printf "source installer (not built)\n"
run_installer "$SOURCE"
expect "stops without a version and downloads nothing" \
    failed_before_download_saying "has no release version"

run_installer "$SOURCE" "$PINNED_VERSION"
expect "PURPLE_VERSION=$PINNED_VERSION still works" asked_for "$PINNED_VERSION"

printf "Linux target\n"
make_linux_bin "$work/linux-ldd"
add_ldd "$work/linux-ldd"
make_linux_bin "$work/linux-bare"

run_on_linux "$work/linux-ldd" x86_64 glibc
expect "glibc on x86_64 gets the gnu build" asked_for_target "x86_64-unknown-linux-gnu"
run_on_linux "$work/linux-ldd" aarch64 glibc
expect "glibc on aarch64 gets the gnu build" asked_for_target "aarch64-unknown-linux-gnu"
run_on_linux "$work/linux-ldd" x86_64 musl
expect "musl on x86_64 gets the musl build" asked_for_target "x86_64-unknown-linux-musl"
run_on_linux "$work/linux-ldd" aarch64 musl
expect "musl on aarch64 gets the musl build" asked_for_target "aarch64-unknown-linux-musl"

# Without ldd the loader file decides. Point the script at a test folder.
mkdir -p "$work/lib-musl" "$work/lib-glibc"
: > "$work/lib-musl/ld-musl-x86_64.so.1"
sed "s|^MUSL_LOADER_DIR=.*|MUSL_LOADER_DIR=\"$work/lib-musl\"|" "$SOURCE" > "$work/install-musl-lib.sh"
sed "s|^MUSL_LOADER_DIR=.*|MUSL_LOADER_DIR=\"$work/lib-glibc\"|" "$SOURCE" > "$work/install-glibc-lib.sh"
expect "the loader folder of the test is in the script" \
    grep -q "^MUSL_LOADER_DIR=\"$work/lib-musl\"" "$work/install-musl-lib.sh"
run_on_linux "$work/linux-bare" x86_64 "" "$work/install-musl-lib.sh"
expect "no ldd and a musl loader gets the musl build" asked_for_target "x86_64-unknown-linux-musl"
run_on_linux "$work/linux-bare" x86_64 "" "$work/install-glibc-lib.sh"
expect "no ldd and no musl loader gets the gnu build" asked_for_target "x86_64-unknown-linux-gnu"

printf "update hint\n"
# A full install into a test folder. The script is only run when its install
# folder was replaced, so nothing can land in /usr/local/bin.
mkdir -p "$work/prefix/bin" "$work/payload"
printf '#!/bin/sh\n' > "$work/payload/purple"
tar -czf "$work/archive.tar.gz" -C "$work/payload" purple
sed "s|^INSTALL_DIR=.*|INSTALL_DIR=\"$work/prefix/bin\"|" "$SOURCE" > "$work/install-prefix.sh"
make_linux_bin "$work/linux-ok"
add_ldd "$work/linux-ok"
add_working_curl "$work/linux-ok"
if grep -q "^INSTALL_DIR=\"$work/prefix/bin\"" "$work/install-prefix.sh"; then
    run_on_linux "$work/linux-ok" x86_64 glibc "$work/install-prefix.sh"
    expect "glibc install completes in the test folder" installed_test_copy
    expect "glibc is told to run purple update" says "$UPDATE_HINT_GLIBC"
    expect "glibc is not told to run the installer again" lacks "$UPDATE_HINT_MUSL"
    rm -f "$work/prefix/bin/purple"
    run_on_linux "$work/linux-ok" x86_64 musl "$work/install-prefix.sh"
    expect "musl install completes in the test folder" installed_test_copy
    expect "musl is told to run the installer again" says "$UPDATE_HINT_MUSL"
    expect "musl is not told to run purple update" lacks "purple update"
else
    expect "the install folder of the test is in the script" false
fi

printf "network\n"
expect "never calls api.github.com" never_called_api
expect "only requests release downloads" only_release_downloads

exit "$FAIL"
