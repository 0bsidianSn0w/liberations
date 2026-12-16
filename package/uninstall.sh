#!/bin/sh
# Removes Liberations. Return your books first: downloaded ones can only be returned from here.
# Library cards and the Kindle's key are in /var/local/liberations, which is also removed.
to=/var/tmp/liberations
[ -x $to/liberations ] && $to/liberations stop
sh /mnt/us/liberations/app/koreader.sh remove
rm -rf $to /var/local/liberations /mnt/us/liberations/app /mnt/us/extensions/liberations
rmdir /mnt/us/liberations 2>/dev/null
s=/mnt/us/documents/Liberations.sh
grep -q "^# Liberations scriptlet" $s 2>/dev/null && rm -f $s
exit 0
