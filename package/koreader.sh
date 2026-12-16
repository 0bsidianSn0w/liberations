#!/bin/sh
# Adds the plugin to KOReader, if it's installed, or takes it away: koreader.sh add | remove
ko=/mnt/us/koreader
[ -d $ko/plugins ] || exit 0
from=$(cd "$(dirname "$0")" && pwd)
plugin=$ko/plugins/liberations.koplugin
patch=$ko/patches/2-liberations.lua
if [ "$1" = remove ]; then
    rm -f $plugin/*.lua $patch
    rmdir $plugin 2>/dev/null
    exit 0
fi
mkdir -p $plugin $ko/patches
cp "$from"/liberations.koplugin/*.lua $plugin/
cp "$from/2-liberations.lua" $patch
