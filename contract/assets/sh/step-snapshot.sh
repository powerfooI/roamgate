
set -eu
umask 077
export LC_ALL=C
cd {{root}}
export snapshot_root=$(pwd -P)
started=$(date +%s)
fail() { printf 'Last step snapshot refused: %s\n' "$*" >&2; exit 1; }
# Manual publication cannot apply Git's shared-repository permissions.
# Read effective config (including inherited values) before creating storage.
shared=$(git config --get core.sharedRepository) || {
  [ "$?" -eq 1 ] || fail 'cannot read core.sharedRepository'
  shared=umask
}
case "$shared" in
  0|[fF][aA][lL][sS][eE]|umask) ;;
  *) fail 'shared repositories are not supported (core.sharedRepository)';;
esac
git_dir=$(git rev-parse --absolute-git-dir)
objects=$(git rev-parse --git-path objects)
# Git reads this path back (alternates): Git for Windows' shell names it
# as Windows does (pwd -W, C:/...); other shells have no -W.
objects=$(cd "$objects" && { pwd -W 2>/dev/null || pwd -P; })
# Nonstandard Git directories are not implicitly ignored like .git. Exclude
# their actual subtrees, including shared metadata for linked worktrees.
set -- .
for directory in "$git_dir" "$(git rev-parse --git-common-dir)"; do
  directory=$(cd "$directory" && pwd -P)
  case "$directory" in
    "$snapshot_root"/*) set -- "$@" ":(top,exclude,literal)${directory#"$snapshot_root"/}";;
  esac
done
quarantine="$git_dir/roamgate-last-step-capture"
# An OS lock (flock(2); Git for Windows' perl emulates it over LockFileEx)
# on fd 9 is held while this shell or any child that inherited the fd
# lives, whatever host or PID namespace it runs in. Under it, a quarantine
# left behind is a dead capture's and is reclaimed. Without flock or perl
# the capture runs unlocked and a leftover quarantine still refuses.
exec 9>>"$git_dir/roamgate-last-step-capture-lock"
locked=1
lock_status=0
flock -n -E 75 9 2>/dev/null || lock_status=$?
if [ "$lock_status" -ne 0 ] && [ "$lock_status" -ne 75 ]; then
  lock_status=0
  perl -e 'use Fcntl qw(:flock); open(my $fd, ">>&=", 9) or exit 2;
    flock($fd, LOCK_EX | LOCK_NB) and exit 0; exit($!{EWOULDBLOCK} ? 75 : 2)' 2>/dev/null || lock_status=$?
fi
case $lock_status in
  0) ;;
  75) fail "capture locked at $quarantine by a running capture";;
  *) locked=;;
esac
# This version's captures mark their quarantine as locked; an unmarked one
# may be an earlier version's live capture until it is an hour old.
if [ -n "$locked" ] && [ -d "$quarantine" ]; then
  if [ -f "$quarantine/locked" ] ||
    [ -n "$(find "$quarantine" -maxdepth 0 -mmin +60 2>/dev/null)" ]; then
    rm -rf "$quarantine" || fail "cannot reclaim a dead capture's $quarantine"
  fi
fi
mkdir "$quarantine" 2>/dev/null || fail "capture locked at $quarantine; see docs/ARCHITECTURE.md"
[ -z "$locked" ] || : > "$quarantine/locked"
# A signal leaves the quarantine to its owner: a child may still write
# there; the lock reclaims it once they are all gone. The flag, not only
# `trap - EXIT`, which bash 3.2 (macOS' sh) does not honour from inside
# another trap.
signalled=
cleanup() { if [ -z "$signalled" ]; then rm -rf "$quarantine"; fi; }
trap cleanup EXIT
trap 'signalled=1; trap - EXIT; exit 1' HUP INT TERM
printf '%s\n' "$$" > "$quarantine/owner-pid"
# Fail closed if this shell cannot enforce the per-file disk bound.
# (512-byte blocks in sh, 1 KiB in bash: either holds a 50 MB file.)
# Git for Windows' shell (MSYS/Cygwin) cannot set the limit at all: there,
# dd's count and the total budget below still bound every copy.
if ! ulimit -f 131072 2>/dev/null; then
  case $(uname -s) in
    MINGW*|MSYS*|CYGWIN*) ;;
    *) fail 'file size limits unavailable';;
  esac
fi
case "$objects$git_dir" in *'
'*) fail 'object directory contains a newline';; esac
mkdir "$quarantine/objects" "$quarantine/objects/info" "$quarantine/files" "$quarantine/sources"
printf '%s\n' "$objects" > "$quarantine/objects/info/alternates"
index=$(git rev-parse --git-path index)
export GIT_OBJECT_DIRECTORY="$quarantine/objects"
export GIT_INDEX_FILE="$quarantine/index"
# Preserve staged gitlinks and skip-worktree metadata without writing the real index.
if [ -f "$index" ]; then
  # -p: its timestamp is what tells Git which entries are racily clean.
  cp -p "$index" "$GIT_INDEX_FILE"
elif git rev-parse --verify --quiet 'HEAD^{commit}' >/dev/null; then
  git read-tree HEAD
else
  git read-tree --empty
fi
git ls-files --cached --others --exclude-standard -z -- "$@" > "$quarantine/paths"
# Untracked files over 50 MB are left out, named on the output;
# a tracked file over 50 MB, or more than 128 MiB in all, refuses it.
git -c core.quotepath=off ls-files --others --exclude-standard -- "$@" > "$quarantine/untracked"
git ls-files --cached --others --exclude-standard -- "$@" > "$quarantine/quoted-paths"
# Preserve sparse entries in one batch; materialized files override them below.
git ls-files -t --stage -- "$@" > "$quarantine/index-entries"
awk 'substr($0, 1, 2) == "S " { print substr($0, 3) }' "$quarantine/index-entries" > "$quarantine/sparse-entries"
git check-attr filter --stdin < "$quarantine/quoted-paths" > "$quarantine/attributes"
if grep -Ev ': filter: (unspecified|unset)$' "$quarantine/attributes" > /dev/null; then
  fail 'Git filter attributes are not supported'
fi
if [ -n "$(tr -cd '\n\t' < "$quarantine/paths" | tr '\n\t' xx)" ]; then
  fail 'newline/tab filenames are not supported'
fi
# A tracked regular file whose index entry still matches the worktree keeps
# its indexed blob: it is not read or copied again, which on a large clone
# is most of the capture's time. The private index's refresh settles
# stat-only changes; the worktree's .gitattributes are not read there
# (GIT_ATTR_SOURCE, the empty tree), so a racing edit cannot start a clean
# filter. Everything else (changed, untracked, sparse, assume-unchanged,
# unmerged, links) goes through the bounded copy below.
empty_tree=$(git hash-object -t tree /dev/null)
GIT_ATTR_SOURCE=$empty_tree git -c core.fsmonitor=false update-index -q --refresh > /dev/null 2>&1 || :
# Each listing is written whole first: a failing Git must refuse, not
# leave an empty list behind a pipe.
GIT_ATTR_SOURCE=$empty_tree git -c core.fsmonitor=false diff-files --name-only -z -- "$@" > "$quarantine/dirty-z"
tr '\0' '\n' < "$quarantine/dirty-z" > "$quarantine/dirty"
git ls-files -v -s -z -- "$@" > "$quarantine/listed-z"
tr '\0' '\n' < "$quarantine/listed-z" > "$quarantine/listed"
awk -F '\t' -v entries="$quarantine/clean-entries" -v clean="$quarantine/clean" '
  FILENAME == ARGV[1] { dirty[$0] = 1; next }
  {
    path = substr($0, index($0, "\t") + 1)
    split($1, field, " ")
    if (field[1] == "H" && field[4] == "0" && (field[2] == "100644" || field[2] == "100755") && !(path in dirty)) {
      printf "%s %s 0\t%s\n", field[2], field[3], path > entries
      print path > clean
    }
  }' "$quarantine/dirty" "$quarantine/listed"
: >> "$quarantine/clean"
: >> "$quarantine/clean-entries"
tr '\0' '\n' < "$quarantine/paths" |
  awk 'FILENAME == ARGV[1] { clean[$0] = 1; next } !($0 in clean)' "$quarantine/clean" - |
  tr '\n' '\0' > "$quarantine/copied-paths"
# Keep gitlinks without dereferencing their directories. All other symlinks,
# including symlink ancestors, are refused rather than followed.
touch "$quarantine/gitlinks"
printf '0 0\n' > "$quarantine/budget"
export quarantine
xargs -0 sh -c '
  set -eu
  fail() { printf "Last step snapshot refused: %s\n" "$*" >&2; exit 1; }
  read count total < "$quarantine/budget"
  for path do
    cd "$snapshot_root"
    # Untracked nested repositories are listed with a trailing slash.
    path=${path%/}
    case "$path" in *"
"*|*"	"*) fail "newline/tab filenames are not supported";; esac
    file="./$path"
    parent="$file"
    while :; do
      [ ! -L "$parent" ] || fail "symlink: $path"
      [ ! -d "$parent" ] || [ -x "$parent" ] || fail "unreadable directory: $path"
      case "$parent" in */*) parent=${parent%/*};; *) break;; esac
    done
    if [ -d "$file" ]; then
      # Working repositories are gitlinks even when absent from the index.
      # Only uninitialized submodules need the indexed commit as a fallback.
      if [ -e "$file/.git" ]; then
        oid=$(git -C "$file" rev-parse --verify HEAD)
      else
        entry=$(git ls-files --stage -- ":(literal)$path")
        case "$entry" in
          "160000 "*) set -- $entry; oid=$2;;
          *) fail "non-file: $path";;
        esac
      fi
      printf "160000 %s\t%s\0" "$oid" "$path" >> "$quarantine/gitlinks"
      continue
    fi
    [ -e "$file" ] || continue
    [ -f "$file" ] && [ -r "$file" ] || fail "unreadable or special file: $path"
    count=$((count + 1))
    [ "$count" -le 10000 ] || fail "more than 10000 files"
    # dd reads at most 50 MB + one byte, even if a file grows after listing.
    # The destination is a numbered regular file, never a worktree pathname.
    # Pin the containing directory as cwd as well as the final inode. A raced
    # ancestor symlink must not redirect the read outside the checkout.
    expected="$snapshot_root"
    case "$path" in */*) expected="$snapshot_root/${path%/*}";; esac
    cd -P "$expected" || fail "directory changed: $path"
    [ "$PWD" = "$expected" ] || fail "symlink ancestor: $path"
    file="./${path##*/}"
    ln -P "$file" "$quarantine/sources/$count" || fail "cannot pin file: $path"
    [ -f "$quarantine/sources/$count" ] && [ ! -L "$quarantine/sources/$count" ] || fail "file changed type: $path"
    report=$(dd if="$quarantine/sources/$count" of="$quarantine/files/$count" bs=52428801 count=1 2>&1) || fail "cannot read: $path"
    # GNU/BSD dd reports records in/out followed by the byte count (LC_ALL=C).
    set -- $report
    shift 6
    size=$1
    case "$size" in ""|*[!0-9]*) fail "unsupported dd byte count";; esac
    # An untracked file over 50 MB is left out.
    if [ "$size" -gt 52428800 ] &&
      grep -Fxq -- "$path" "$quarantine/untracked"; then
      printf "%s\n" "$path" >> "$quarantine/skipped"
      rm -f "$quarantine/files/$count" "$quarantine/sources/$count"
      count=$((count - 1))
      continue
    fi
    [ "$size" -le 52428800 ] || fail "file exceeds 50 MB: $path"
    total=$((total + size))
    [ "$total" -le 134217728 ] || fail "worktree exceeds 128 MiB"
    mode=100644
    [ ! -x "$quarantine/sources/$count" ] || mode=100755
    printf "%s\t%s\n" "$mode" "$path" >> "$quarantine/metadata"
    printf "%s\n" "$quarantine/files/$count" >> "$quarantine/blob-paths"
  done
  printf "%s %s\n" "$count" "$total" > "$quarantine/budget"
' sh < "$quarantine/copied-paths"
git read-tree --empty
tr '\n' '\0' < "$quarantine/clean-entries" | git update-index -z --index-info
git update-index --index-info < "$quarantine/sparse-entries"
git update-index -z --index-info < "$quarantine/gitlinks"
if [ -f "$quarantine/blob-paths" ]; then
  # --no-filters is essential: a racing .gitattributes/config edit cannot
  # spawn an unbounded clean filter after the attribute check.
  git -c core.bigFileThreshold=16m hash-object -w --no-filters --stdin-paths < "$quarantine/blob-paths" > "$quarantine/hashes"
  paste "$quarantine/hashes" "$quarantine/metadata" | awk -F '	' '{ printf "%s %s\t%s%c", $2, $1, $3, 0 }' > "$quarantine/entries"
  git update-index -z --index-info < "$quarantine/entries"
fi
tree=$(git write-tree)
# Publish blobs before trees, and child trees before parents. Interruption
# can leave unreachable complete objects, but not trees with missing children.
git ls-tree -r -t "$tree" | awk '$2 == "tree" { trees[++count]=$3 } END { for (i=count; i>0; i--) print trees[i] }' > "$quarantine/trees"
printf '%s\n' "$tree" >> "$quarantine/trees"
# This is a host-local deadline, not a promise of remote SSH termination.
[ "$(( $(date +%s) - started ))" -lt 9 ] || fail 'capture deadline exceeded'
publish() {
  while IFS= read -r oid; do
    prefix=${oid%${oid#??}}
    name=${oid#??}
    object="$quarantine/objects/$prefix/$name"
    [ -f "$object" ] || continue
    target="$objects/$prefix/$name"
    [ -d "$objects/$prefix" ] || mkdir "$objects/$prefix"
    # Non-overwriting hard links expose only the completed object inode.
    ln "$object" "$target" 2>/dev/null || [ -f "$target" ] || fail 'cannot publish object (hard links required)'
  done
}
if [ -f "$quarantine/hashes" ]; then publish < "$quarantine/hashes"; fi
publish < "$quarantine/trees"
if [ -f "$quarantine/skipped" ]; then
  while IFS= read -r skipped; do printf 'skipped	%s\n' "$skipped"; done < "$quarantine/skipped"
fi
cleanup
trap - EXIT
printf '%s\n' "$tree"
