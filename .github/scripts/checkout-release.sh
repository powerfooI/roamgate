#!/usr/bin/env bash
set -euo pipefail

# A dry run (no release tag) builds the commit it runs on, the one the first
# job validated in the later jobs.
if [[ -z "${RELEASE_TAG:-}" ]]; then
  sha="$(git rev-parse --verify HEAD)"
  if [[ -n "${EXPECTED_SHA:-}" ]]; then
    test "$EXPECTED_SHA" = "$sha"
  fi
  echo "sha=$sha" >> "$GITHUB_OUTPUT"
  exit 0
fi

stable_tag='^v[0-9]+[.][0-9]+[.][0-9]+$'
alpha_tag='^v[0-9]+[.][0-9]+[.][0-9]+-alpha[.][1-9][0-9]*$'
if [[ "$RELEASE_TAG" =~ $alpha_tag ]]; then
  branch=devel
elif [[ "$RELEASE_TAG" =~ $stable_tag ]]; then
  branch=main
else
  echo "Invalid release tag: $RELEASE_TAG" >&2
  exit 1
fi
ref="refs/tags/$RELEASE_TAG"
test "$(git cat-file -t "$ref")" = tag
sha="$(git rev-parse --verify "$ref^{commit}")"
if ! git merge-base --is-ancestor "$sha" "origin/$branch"; then
  echo "$RELEASE_TAG is not on origin/$branch" >&2
  exit 1
fi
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
