#!/usr/bin/env bash
# Git shares the hooks directory across worktrees. Older branches may lack the runner.
set -euo pipefail
[[ "$(uname -s)" == Darwin ]] || exit 0
hook="$(git rev-parse --git-path hooks/pre-push)"
if [[ -e "$hook" || -L "$hook" ]]; then
  if cmp -s scripts/apple-pre-push "$hook" && [[ -x "$hook" ]]; then
    exit 0
  fi
  echo "Existing pre-push hook at $hook. Chain scripts/apple-pre-push with the same Git input." >&2
  exit 1
fi
mkdir -p "$(dirname "$hook")"
install -m 755 scripts/apple-pre-push "$hook"
