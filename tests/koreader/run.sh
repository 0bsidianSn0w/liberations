#!/bin/sh
# Runs the plugin against stand-ins for KOReader, with the real liberations program.
set -eu
cd "$(dirname "$0")/../.."
cargo build --quiet --bins --examples
work=$(mktemp -d -p /dev/shm)
trap 'rm -rf "$work"' EXIT
cp -r package/liberations.koplugin "$work/plugin"
cp target/debug/liberations "$work/plugin/"
export LIBERATIONS_HOME="$work/home" LIBERATIONS_RAM="$work/ram"
for loan in "current 3600" "ended -5" "short 8"; do
    set -- $loan
    target/debug/examples/make_test_loan "$work/home" "$work/$1 'loan'.loan" "$2"
done
luajit tests/koreader/test.lua "$work"
