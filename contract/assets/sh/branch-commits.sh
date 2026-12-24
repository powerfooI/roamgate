set -eu
{{git}} rev-list --count --no-merges {{base}}..{{head}} --
{{#list}}printf '\n--stack-commits--\n'
{{git}} log --no-merges -n {{count}} --format='%H%x09%s' {{base}}..{{head}} --
{{/list}}
