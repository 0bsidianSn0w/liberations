#!/bin/sh
# Name: Liberations
# Author: Library books
# DontUseFBInk
# Icon: data:image/png;base64,@ICON@
# Liberations scriptlet
app=/mnt/us/liberations/app/launch.sh
[ -f $app ] && exec sh $app
exec /var/local/kmc/bin/kpm launch liberations
