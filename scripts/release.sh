#!/usr/bin/env bash
# Tag an already tested main commit. Never push a branch or edit version files.
set -euo pipefail
tag=${1:?usage: scripts/release.sh vX.Y.Z}
[[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Expected vX.Y.Z" >&2; exit 1; }
sha=$(git rev-parse HEAD)
remote=$(git ls-remote --exit-code origin refs/heads/main)
[[ ${remote%%[[:space:]]*} == "$sha" ]] || { echo "HEAD must match origin/main" >&2; exit 1; }
status=$(gh run list --workflow ci.yml --branch main --event push --commit "$sha" \
    --limit 1 --json conclusion --jq '.[0].conclusion')
[[ $status == success ]] || { echo "No successful main CI run for $sha yet" >&2; exit 1; }
git push origin "$sha:refs/tags/$tag"
