#!/usr/bin/env bash
# Fails when a test run left something in its temporary directory: CI points
# TMPDIR (TMP and TEMP on Windows) at an empty directory of the job's own
# for the test steps, then runs this on it. A test removes what it makes,
# also when it fails; a killed run's leftovers are swept by the next run
# (scripts/stale-temp.ts, roamgate_base::stale_temp), never by CI.
#
# Usage: scripts/check-temp-clean.sh <directory>
set -euo pipefail
dir=${1:?usage: check-temp-clean.sh <directory>}
# Caches the tools keep there on purpose (Node's compile cache).
allowed='^(node-compile-cache)$'
left=$(ls -A "$dir" | grep -Ev "$allowed" || true)
if [ -z "$left" ]; then
  echo "Nothing left in $dir."
  exit 0
fi
echo "The tests left $(printf '%s\n' "$left" | wc -l | tr -d ' ') entries in $dir:"
while IFS= read -r name; do
  echo "  $name"
  if [ -d "$dir/$name" ]; then
    (cd "$dir/$name" && find . -mindepth 1 -maxdepth 3 | head -10 | sed 's/^/    /')
  fi
done <<<"$left"
exit 1
