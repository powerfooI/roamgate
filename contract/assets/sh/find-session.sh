
set -eu
id={{id}}
root="{{root}}"
[ -d "$root" ] || exit 44
latest=""
latest_mtime=0
# Where agents keep their transcripts, at most two levels down (a project
# or working directory's folder, a link followed as any path is): globs,
# never a walk of the whole tree.
for candidate in {{globs}}; do
  [ -f "$candidate" ] || continue
  mtime="$(stat -c %Y "$candidate" 2>/dev/null || stat -f %m "$candidate")"
  if [ "$mtime" -ge "$latest_mtime" ]; then
    latest="$candidate"
    latest_mtime="$mtime"
  fi
done
[ -n "$latest" ] || exit 44
size="$(stat -c %s "$latest" 2>/dev/null || stat -f %z "$latest")"
path64="$(printf '%s' "$latest" | base64 | tr -d '\n')"
printf '%s\t%s\t%s\n' "$size" "$latest_mtime" "$path64"
