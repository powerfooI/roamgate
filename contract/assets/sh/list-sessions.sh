set -eu
dir="{{dir}}"
[ -d "$dir" ] || exit 0
for candidate in "$dir"/*{{suffix}}; do
  [ -f "$candidate" ] || continue
  size="$(stat -c %s "$candidate" 2>/dev/null || stat -f %z "$candidate")"
  mtime="$(stat -c %Y "$candidate" 2>/dev/null || stat -f %m "$candidate")"
  path64="$(printf '%s' "$candidate" | base64 | tr -d '\n')"
  printf '%s\t%s\t%s\n' "$size" "$mtime" "$path64"
done
