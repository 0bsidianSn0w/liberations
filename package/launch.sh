#!/bin/sh
# Opens Liberations, or brings it back if it's already open. "launch.sh kual" is for KUAL.
#
# It runs from a copy in /var/tmp. Run from the USB drive, it would crash when the drive is
# handed to a computer or the app is updated.
#
# This ends when Liberations does. If it ended sooner, the Kindle would put its home screen in front.
umask 022
from=$(cd "$(dirname "$0")" && pwd)
# Loans are kept where only root can read them. The jailbreak lets its own apps become root.
su=/var/local/mkk/su
if [ "$(id -u)" != 0 ] && [ -z "$LIBERATIONS_ROOT" ] && [ -x $su ]; then
    LIBERATIONS_ROOT=tried exec $su -c "sh '$from/launch.sh' $1"
fi
cd / || exit 1
# KUAL closes as it starts this, which brings the home screen back over whatever is there.
[ "$1" = kual ] && sleep 2
to=/var/tmp/liberations
# One that is a link, or that somebody else owns, could be anything.
if [ ! -O $to ] || [ -L $to ] || ! cmp -s "$from/BUILD" $to/BUILD; then
    [ -x $to/liberations ] && [ -O $to ] && $to/liberations stop
    rm -rf $to
    mkdir $to && cp "$from/liberations" $to/ && chmod 755 $to/liberations && cp "$from/BUILD" $to/ || {
        rm -rf $to
        echo "There isn't enough free memory to open Liberations."
        exit 1
    }
    sh "$from/koreader.sh" add
fi
# KOReader may have been installed since.
[ -f /mnt/us/koreader/plugins/liberations.koplugin/main.lua ] || sh "$from/koreader.sh" add
setsid $to/liberations app </dev/null >$to/log 2>&1 &
wait $!
