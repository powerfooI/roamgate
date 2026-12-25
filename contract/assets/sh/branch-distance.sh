set -eu
for base in {{bases}}; do
  {{git}} rev-list --first-parent --count "$base..{{head}}" --
done
