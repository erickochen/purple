#!/usr/bin/env bash
# Builds the docs to site/dist/docs. Installs first when the lockfile is newer
# than the installed packages.
set -euo pipefail

docs_dir="$(cd "$(dirname "$0")/../../site/docs" && pwd)"
stamp="$docs_dir/node_modules/.package-lock.json"

# The docs build sends no usage data.
export ASTRO_TELEMETRY_DISABLED=1

if [[ ! -f "$stamp" || "$docs_dir/package-lock.json" -nt "$stamp" ]]; then
    npm ci --prefix "$docs_dir"
fi
npm run build --prefix "$docs_dir"
