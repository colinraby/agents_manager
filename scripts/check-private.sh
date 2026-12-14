#!/bin/sh
# Stops personal details from reaching this public repo.
#
#   scripts/check-private.sh                    checks what is staged for the next commit
#   scripts/check-private.sh origin/main..HEAD  checks those commits: changes, messages, authors
#   scripts/check-private.sh --all              checks every commit on this branch and every file
#   scripts/check-private.sh --message FILE     checks a commit message
#
# It always looks for your home folder path and for common secret keys. Your
# own private words go in ~/.ground-control/private-terms.txt, which stays on
# your Mac: one pattern per line (a word, a phrase or an extended regular
# expression), matched without regard to case. Start a line with "case:" to
# match case exactly. Lines that start with # are notes.
#
# The git hooks in .githooks run this before every commit and push. Turn them
# on once per clone:  git config core.hooksPath .githooks
set -u

quiet=0
if [ "${1:-}" = "--quiet" ]; then quiet=1; shift; fi

root=$(git rev-parse --show-toplevel) || exit 2
cd "$root" || exit 2
terms="${GC_HOME:-$HOME/.ground-control}/private-terms.txt"
work=$(mktemp -d) || exit 2
trap 'rm -rf "$work"' EXIT

# Patterns everyone gets: this Mac's home folder, and keys that must never be shared.
{
  printf '%s\n' "$HOME" | sed 's/[][\.*^$(){}?+|/]/\\&/g'
  printf '%s\n' 'ATATT3x[A-Za-z0-9_=-]{20,}' 'gh[pousr]_[A-Za-z0-9]{30,}' 'github_pat_[A-Za-z0-9_]{30,}' \
    'sk-ant-[A-Za-z0-9_-]{20,}' '-----BEGIN [A-Z ]*PRIVATE KEY-----'
} > "$work/exact"
: > "$work/loose"
if [ -f "$terms" ]; then
  grep -v -E '^[[:space:]]*(#|$)' "$terms" | grep -E '^case:' | sed 's/^case://' >> "$work/exact"
  grep -v -E '^[[:space:]]*(#|$)' "$terms" | grep -v -E '^case:' >> "$work/loose"
elif [ "$quiet" = 0 ]; then
  echo "Note: $terms does not exist, so only the built-in checks run."
fi

# Gather what would become public: added lines, file names, messages, authors.
if [ $# -eq 0 ]; then
  what="what is staged"
  {
    echo "author: $(git var GIT_AUTHOR_IDENT | sed 's/ [0-9]* [-+][0-9]*$//')"
    echo "committer: $(git var GIT_COMMITTER_IDENT | sed 's/ [0-9]* [-+][0-9]*$//')"
    git diff --cached --name-only | sed 's/^/file: /'
    git diff --cached -U0 --no-color | grep -E '^\+' | grep -v -E '^\+\+\+ '
  } > "$work/text"
elif [ "$1" = "--message" ]; then
  what="the commit message"
  grep -v -E '^#' "$2" > "$work/text"
else
  : > "$work/tree"
  if [ "$1" = "--all" ]; then
    what="every commit on this branch and every file"
    set -- HEAD
    git grep -n -I -e '' HEAD -- . | sed 's/^HEAD:/file: /' > "$work/tree"
  else
    what="commits $*"
  fi
  {
    git log --no-color --format='commit %h%nauthor: %an <%ae>%ncommitter: %cn <%ce>%nmessage: %B' "$@" || exit 2
    git log --no-color --format= --name-only "$@" | grep -v '^$' | sort -u | sed 's/^/file: /'
    git log --no-color --format= -p -U0 "$@" | grep -E '^\+' | grep -v -E '^\+\+\+ '
    cat "$work/tree"
  } > "$work/text"
fi

found=0
if [ -s "$work/exact" ] && grep -n -E -f "$work/exact" "$work/text" > "$work/hits"; then found=1; fi
if [ -s "$work/loose" ] && grep -n -i -E -f "$work/loose" "$work/text" >> "$work/hits"; then found=1; fi

if [ "$found" = 1 ]; then
  echo "Personal details found in $what:" >&2
  sort -t: -k1,1n -u "$work/hits" | cut -d: -f2- | cut -c1-200 | sed 's/^/  /' | head -40 >&2
  echo "Nothing was sent. Replace these with made-up examples, or keep them in ~/.ground-control or CLAUDE.local.md." >&2
  echo "If the author line is the problem, set this clone's address: git config user.email <your no-reply address>" >&2
  exit 1
fi
[ "$quiet" = 1 ] || echo "No personal details found in $what."
exit 0
