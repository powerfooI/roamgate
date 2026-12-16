
# Line counts of untracked files, their paths NUL-separated on stdin: a
# throwaway index holds them as intent-to-add, and one diff counts them
# all (a process per file is slow on a large checkout and over SSH).
dir=$(mktemp -d 2>/dev/null || mktemp -d -t roamgate-untracked) || exit 0
trap 'rm -rf "$dir"' EXIT
cat > "$dir/paths"
if GIT_LITERAL_PATHSPECS=1 GIT_INDEX_FILE="$dir/index" git -C {{root}} add -N --pathspec-from-file="$dir/paths" --pathspec-file-nul >/dev/null 2>&1 &&
  GIT_INDEX_FILE="$dir/index" git -C {{root}} -c core.quotepath=false diff --no-ext-diff --no-renames --numstat > "$dir/counts" 2>/dev/null; then
  cat "$dir/counts"
  exit 0
fi
# Git before 2.25, a file gone since the listing or one Git cannot read:
# one count per file. The loop's status is only its last file's; keep the
# other counts.
xargs -0 sh -c 'for p in "$@"; do git -C "$0" -c core.quotepath=false diff --no-ext-diff --no-index --numstat -- /dev/null "$p"; done' {{root}} < "$dir/paths"
exit 0
