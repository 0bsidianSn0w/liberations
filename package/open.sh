#!/bin/sh
# Finds Liberations, whichever way it was installed, and opens it. Used by KUAL, which may not be
# root, as `kpm launch` has to be. The app's own script sees to that.
for app in /mnt/us/liberations/app /mnt/us/kmc/kpm/packages/liberations; do
    [ -f $app/launch.sh ] && exec sh $app/launch.sh "$@"
done
