#!/usr/bin/env bash
# Write the server.json that lists a release in the MCP Registry.
#
# Usage:
#   scripts/build-server-json.sh <version> <checksum-dir> [output]
#
# Example:
#   scripts/build-server-json.sh 4.0.0 sums server.json
#
# <checksum-dir> holds the purple-<version>-<target>.mcpb.sha256 files of
# the release. Each one becomes a package that points at the .mcpb bundle
# on the GitHub release. Output defaults to server.json.
#
# Requires:
#   jq

set -euo pipefail

VERSION="${1:?missing version (e.g., 4.0.0)}"
SUMS="${2:?missing directory with the .mcpb.sha256 files}"
OUTPUT="${3:-server.json}"

NAME="io.github.erickochen/purple"
REPO_URL="https://github.com/erickochen/purple"
DOWNLOADS="${REPO_URL}/releases/download/v${VERSION}"
ICON="https://raw.githubusercontent.com/erickochen/purple/master/mcpb/icon.png"
DESCRIPTION="Terminal SSH manager. Run commands on the hosts in your SSH config, within limits you set."

# The registry accepts at most this many characters in a description.
DESCRIPTION_MAX=100
if [ "${#DESCRIPTION}" -gt "$DESCRIPTION_MAX" ]; then
  echo "error: description is ${#DESCRIPTION} characters, the registry takes ${DESCRIPTION_MAX}" >&2
  exit 1
fi

packages='[]'
for sum in "$SUMS"/purple-"$VERSION"-*.mcpb.sha256; do
  if [ ! -f "$sum" ]; then
    echo "error: no .mcpb.sha256 file for ${VERSION} in ${SUMS}" >&2
    exit 1
  fi
  hash="$(awk 'NR == 1 { print $1 }' "$sum")"
  if ! printf '%s' "$hash" | grep -Eq '^[a-f0-9]{64}$'; then
    echo "error: ${sum} does not start with a SHA-256 hash" >&2
    exit 1
  fi
  bundle="$(basename "$sum" .sha256)"
  packages="$(jq -c \
    --arg url "${DOWNLOADS}/${bundle}" \
    --arg version "$VERSION" \
    --arg hash "$hash" \
    '. + [{
      registryType: "mcpb",
      identifier: $url,
      version: $version,
      fileSha256: $hash,
      transport: {type: "stdio"}
    }]' <<<"$packages")"
done

jq -n \
  --arg name "$NAME" \
  --arg description "$DESCRIPTION" \
  --arg version "$VERSION" \
  --arg repo "$REPO_URL" \
  --arg icon "$ICON" \
  --argjson packages "$packages" \
  '{
    "$schema": "https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json",
    name: $name,
    title: "purple",
    description: $description,
    version: $version,
    websiteUrl: "https://getpurple.sh",
    repository: {url: $repo, source: "github"},
    icons: [{src: $icon, mimeType: "image/png", sizes: ["512x512"]}],
    packages: $packages
  }' > "$OUTPUT"

echo "built: $OUTPUT ($(jq '.packages | length' "$OUTPUT") packages)"
