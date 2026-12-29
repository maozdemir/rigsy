#!/usr/bin/env bash
# Prints the version to release from the current commit.
#
# Reads the commit messages since the last vX.Y.Z tag:
#   "feat: ..."                              raises the middle number
#   "feat!: ..." or a "BREAKING CHANGE:" line raises the first number
#                                            (the middle one while below 1.0)
#   anything else                            raises the last number
# A higher version in Cargo.toml wins, for jumping ahead by hand. A commit that
# was already released keeps its version.
set -euo pipefail
cd "$(dirname "$0")/.."

manifest=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
tags() { grep -E '^v[0-9]+\.[0-9]+\.[0-9]+$' | sort -V | tail -1; }

here=$(git tag --points-at HEAD | tags || true)
if [ -n "$here" ]; then
  echo "${here#v}"
  exit
fi
last=$(git tag --merged HEAD | tags || true)
if [ -z "$last" ]; then
  echo "$manifest"
  exit
fi

IFS=. read -r major minor patch <<<"${last#v}"
log=$(git log --format=%B "$last..HEAD")
if grep -qE '^([a-z]+(\([^)]*\))?!:|BREAKING CHANGE:)' <<<"$log"; then
  if [ "$major" -gt 0 ]; then next="$((major + 1)).0.0"; else next="0.$((minor + 1)).0"; fi
elif grep -qE '^feat(\([^)]*\))?:' <<<"$log"; then
  next="$major.$((minor + 1)).0"
else
  next="$major.$minor.$((patch + 1))"
fi
printf '%s\n' "$next" "$manifest" | sort -V | tail -1
