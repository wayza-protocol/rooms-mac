#!/bin/sh
# Publishes the draft release of a version once Codex QA has walked it (Wayza for Mac 1.0, 9 Dec 2026). Until then the
# draft is hidden from the public and from wayza.com's update feed; after this, every Mac updates to it.
#   scripts/publish-release.sh 1.0.0
set -eu
v="${1:?Give the version, like 1.0.0}"; repo="${REPO:-wayza-protocol/rooms-mac}"
id=$(gh api "repos/$repo/releases?per_page=30" --jq ".[] | select(.draft and .tag_name == \"v$v\") | .id")
[ -n "$id" ] || { echo "No draft for v$v."; exit 1; }
gh api -X PATCH "repos/$repo/releases/$id" -F draft=false -F prerelease=false -f make_latest=true --jq '"Published \(.name): \(.html_url)"'
