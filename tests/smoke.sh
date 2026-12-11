#!/usr/bin/env bash
# Smoke-runs a sightline binary on the shop fixture: `flows --check` must exit 1 with the one
# finding the fixture holds, and 0 with its own report as baseline, from a checkout and from a
# published graph file.
# usage: tests/smoke.sh <sightline binary>
set -euo pipefail
bin=$(realpath "$1")
fixture=$(realpath "$(dirname "$0")/fixtures/shop")
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cp -r "$fixture" "$work/shop"
git -C "$work/shop" init -q -b main
git -C "$work/shop" add -A
git -C "$work/shop" -c user.name=Fixture -c user.email=fixture@example.com -c commit.gpgsign=false \
  commit -q -m fixture

expect() {
  local want=$1
  shift
  local got=0
  "$bin" "$@" >"$work/out" || got=$?
  if [ "$got" != "$want" ]; then
    echo "sightline $*: exit $got, expected $want" >&2
    cat "$work/out" >&2
    exit 1
  fi
}

expect 1 flows --repo "$work/shop" --check
grep -q '^ACL allowances with no observed call: 1$' "$work/out"
grep -q 'the ACL lets reports call orders' "$work/out"
expect 1 flows --repo "$work/shop" --check --json
cp "$work/out" "$work/report.json"
expect 0 flows --repo "$work/shop" --check --baseline "$work/report.json"
expect 0 graph --repo "$work/shop" --out "$work/shop.graph"
expect 1 flows --graph "$work/shop.graph" --check
expect 2 flows --check
echo "smoke test passed"
