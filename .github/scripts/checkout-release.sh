#!/usr/bin/env bash
set -euo pipefail

[[ "$RELEASE_TAG" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]]
ref="refs/tags/$RELEASE_TAG"
test "$(git cat-file -t "$ref")" = tag
sha="$(git rev-parse --verify "$ref^{commit}")"
git merge-base --is-ancestor "$sha" origin/main
# A tag-triggered run must build its triggering commit. Later jobs must build
# the exact commit validated by the first job, even if a tag moves mid-run.
if [[ "$GITHUB_REF_TYPE" == tag ]]; then
  test "$(git rev-parse --verify "$GITHUB_SHA^{commit}")" = "$sha"
fi
if [[ -n "${EXPECTED_SHA:-}" ]]; then
  test "$EXPECTED_SHA" = "$sha"
fi
git checkout --detach "$sha"
echo "sha=$sha" >> "$GITHUB_OUTPUT"
