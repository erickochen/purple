#!/usr/bin/env bash
# Rewrites the CLI reference page of the docs from the clap definition.
set -euo pipefail

cd "$(dirname "$0")/.."
UPDATE_CLI_REFERENCE=1 cargo test --test cli_reference \
    cli_reference_page_matches_the_binary
