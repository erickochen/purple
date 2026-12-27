#!/usr/bin/env bash
# Render the screenshots on the docs pages.
#
# gen-assets --docs writes one intermediate SVG per screen and rsvg-convert
# rasterizes each to a 2x PNG, the same way scripts/render-assets.sh does for
# the marketing set.
#
# Builds a debug binary from the working tree. Set PURPLE_BIN to use another.
#
# Requires: rsvg-convert (librsvg / librsvg2-bin) and both Berkeley Mono and
# JetBrains Mono available to fontconfig. Optional: pngquant for size.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
FONT_DIR="$ROOT/assets/fonts"
PNG_DIR="$ROOT/site/docs/src/assets/screens"
SCALE="${SCALE:-2}"

if ! command -v rsvg-convert >/dev/null 2>&1; then
  echo "error: rsvg-convert not found (install librsvg / librsvg2-bin)" >&2
  exit 1
fi
OWN_BUILD="no"
if [[ -z "${PURPLE_BIN:-}" ]]; then
  OWN_BUILD="yes"
  cargo build --manifest-path "$ROOT/Cargo.toml" --target-dir "$ROOT/target"
  PURPLE_BIN="$ROOT/target/debug/purple"
fi
if [[ ! -x "$PURPLE_BIN" ]]; then
  echo "error: no purple binary at $PURPLE_BIN (unset PURPLE_BIN to build one)" >&2
  exit 1
fi

WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT
SVG_DIR="$WORK_DIR/svg"
NEW_PNG_DIR="$WORK_DIR/png"
RUN_HOME="$WORK_DIR/home"
mkdir -p "$RUN_HOME" "$NEW_PNG_DIR"

# purple gets an empty environment and home, so no user state reaches a screen.
# rsvg-convert keeps the real home, where fontconfig finds the fonts.
env -i HOME="$RUN_HOME" PATH="$PATH" "$PURPLE_BIN" gen-assets "$SVG_DIR" --font-dir "$FONT_DIR" --docs

for svg in "$SVG_DIR"/*.svg; do
  name="$(basename "$svg" .svg)"
  out="$NEW_PNG_DIR/$name.png"
  rsvg-convert -z "$SCALE" "$svg" -o "$out"
  if command -v pngquant >/dev/null 2>&1; then
    pngquant --force --skip-if-larger --quality=70-95 --output "$out" "$out" || true
  fi
  printf '  %s (%s KB)\n' "$name.png" "$(( $(wc -c < "$out") / 1024 ))"
done

# The folder changes only when every screen rendered. It holds exactly the
# current set, so a renamed screen leaves nothing.
mkdir -p "$PNG_DIR"
rm -f "$PNG_DIR"/*.png
mv "$NEW_PNG_DIR"/*.png "$PNG_DIR/"
echo "Wrote PNGs to $PNG_DIR"

# A test compares what purple draws with these fingerprints, so a screen that
# changed without new images fails the build.
# They come from the code in this folder, so they are left alone when the
# images came from another binary.
if [[ "$OWN_BUILD" == "yes" ]]; then
  FINGERPRINT_TEST="asset_gen::tests::docs_screens_match_their_fingerprints"
  (cd "$ROOT" && UPDATE_DOC_FINGERPRINTS=1 cargo test --quiet --lib "$FINGERPRINT_TEST")
  echo "Wrote fingerprints to $PNG_DIR/fingerprints.txt"
else
  echo "Kept the fingerprints: PURPLE_BIN is set, so the images come from another binary"
fi
