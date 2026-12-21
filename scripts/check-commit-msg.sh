#!/usr/bin/env sh
# Usage: check-commit-msg.sh <message-file>
set -eu
subject=$(head -n1 "$1")

case "$subject" in
  Merge\ *|fixup!\ *|squash!\ *) exit 0 ;;
esac

pattern='^(feat|fix|docs|style|refactor|perf|test|build|ci|chore|revert)\([a-z0-9][a-z0-9/-]*\)!?: [^ ].*'
if ! printf '%s\n' "$subject" | grep -Eq "$pattern"; then
  echo "commit subject must follow Conventional Commits with a scope, e.g."
  echo "  feat(tasks): group the list by status"
  echo "got: $subject"
  exit 1
fi

if grep -qiE 'claude|anthropic|openai|chatgpt|copilot|generated with' "$1"; then
  echo "commit message must not mention AI tooling"
  exit 1
fi
