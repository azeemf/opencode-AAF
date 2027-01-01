#!/usr/bin/env bash
# Fails when this fork differs from upstream in a file that script/aaf/footprint.txt does not list.
# After a sync that means a conflict was resolved wrongly (upstream's change was lost) or the fork
# changed an upstream file without recording it.
#
#   script/aaf/check-footprint.sh [<upstream commit>]   (default: upstream/dev)
set -euo pipefail
cd "$(dirname "$0")/../.."
upstream=${1:-upstream/dev}
git merge-base --is-ancestor "$upstream" HEAD || { echo "HEAD does not contain $upstream: merge it first." >&2; exit 1; }
status=0
while IFS= read -r file; do
  listed=0
  while IFS= read -r pattern; do
    case "$pattern" in ""|"#"*) continue ;; esac
    # shellcheck disable=SC2254
    case "$file" in $pattern) listed=1; break ;; esac
  done < script/aaf/footprint.txt
  [ "$listed" = 1 ] || { echo "unexpected difference from upstream: $file" >&2; status=1; }
done < <(git diff --name-only --no-renames "$upstream" HEAD)
[ "$status" = 0 ] && echo "Fork differs from upstream only in the files it owns."
exit "$status"
