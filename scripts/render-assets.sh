#!/usr/bin/env bash
# Render the marketing screenshots.
#
# gen-assets produces intermediate SVGs (Berkeley Mono primary, JetBrains Mono
# embedded as fallback for the glyphs Berkeley lacks). rsvg-convert then
# rasterizes each to a 2x PNG via fontconfig font fallback, the same way a
# terminal substitutes a fallback font. The shipped artifact is a PNG (pixels),
# so no font file is committed to the repository.
#
# The same run writes assets/demo/demo.json, the data behind the interactive
# demo on the landing page.
# DEMO_PAGES limits the demo data to the named pages, for a quick check.
#
# Requires: rsvg-convert (librsvg / librsvg2-bin) and both Berkeley Mono and
# JetBrains Mono available to fontconfig. Optional: pngquant for size.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PURPLE_BIN="${PURPLE_BIN:-$ROOT/target/release/purple}"
FONT_DIR="$ROOT/assets/fonts"
PNG_DIR="${PNG_DIR:-$ROOT/assets/png}"
DEMO_OUT="${DEMO_OUT:-$ROOT/assets/demo/demo.json}"
DEMO_PAGES="${DEMO_PAGES:-}"
SCALE="${SCALE:-2}"

if [[ ! -x "$PURPLE_BIN" ]]; then
  echo "error: purple binary not found at $PURPLE_BIN (set PURPLE_BIN or run cargo build --release)" >&2
  exit 1
fi
if ! command -v rsvg-convert >/dev/null 2>&1; then
  echo "error: rsvg-convert not found (install librsvg / librsvg2-bin)" >&2
  exit 1
fi

WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT
SVG_DIR="$WORK_DIR/svg"
RUN_HOME="$WORK_DIR/home"
mkdir -p "$RUN_HOME"

gen_args=(gen-assets "$SVG_DIR" --font-dir "$FONT_DIR" --demo-out "$DEMO_OUT")
if [[ -n "$DEMO_PAGES" ]]; then
  gen_args+=(--demo-pages "$DEMO_PAGES")
fi
# purple gets an empty environment and home, so no user state reaches a screen.
# rsvg-convert keeps the real home, where fontconfig finds the fonts.
env -i HOME="$RUN_HOME" PATH="$PATH" "$PURPLE_BIN" "${gen_args[@]}"

mkdir -p "$PNG_DIR"
for svg in "$SVG_DIR"/*.svg; do
  name="$(basename "$svg" .svg)"
  out="$PNG_DIR/$name.png"
  rsvg-convert -z "$SCALE" "$svg" -o "$out"
  if command -v pngquant >/dev/null 2>&1; then
    pngquant --force --skip-if-larger --quality=70-95 --output "$out" "$out" || true
  fi
  printf '  %s (%s KB)\n' "$name.png" "$(( $(wc -c < "$out") / 1024 ))"
done
echo "Wrote PNGs to $PNG_DIR"
