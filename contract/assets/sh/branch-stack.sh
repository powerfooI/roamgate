set -eu
{{git}} for-each-ref --format='%(refname)%09%(symref)%09%(objectname)' refs/heads/ refs/remotes/
printf '\n--diff-base-config--\n'
{{git}} config --get init.defaultBranch || test "$?" = 1
printf '\n--stack-head--\n'
if {{git}} rev-parse --verify --quiet {{head}}; then
  printf '\n--stack-history--\n'
  {{git}} log --first-parent -n {{history}} --format=%H {{head}} --
fi
