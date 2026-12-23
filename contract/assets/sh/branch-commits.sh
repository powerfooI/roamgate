set -eu
{{git}} log -n {{count}} --format='%H%x09%s' {{base}}..{{head}} --
