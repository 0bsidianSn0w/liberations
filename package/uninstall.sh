#!/bin/sh
# Removes Liberations. KPM runs it too, with "upgrade" when a new version is about to replace this.
here=$(cd "$(dirname "$0")" && pwd)
to=/var/tmp/liberations
[ -x $to/liberations ] && $to/liberations stop
rm -rf $to
[ "$1" = upgrade ] && exit 0
sh "$here/koreader.sh" remove
rm -rf /mnt/us/extensions/liberations
s=/mnt/us/documents/Liberations.sh
grep -q "^# Liberations scriptlet" $s 2>/dev/null && rm -f $s

# Card numbers and PINs never stay behind. The key does while there are books that need it.
data=/var/local/liberations
rm -f $data/cards.json $data/books.json
if ls "/mnt/us/Library books/"*.loan >/dev/null 2>&1; then
    echo "You still have library books here. Install Liberations again to read or return them."
else
    rm -rf $data
fi
# KPM removes its own folder.
[ "$here" = /mnt/us/liberations/app ] && rm -rf /mnt/us/liberations
exit 0
