#!/bin/sh
# Run by KPM, in the package's folder.
# A copy installed over USB would be opened instead of this one. Cards and books are elsewhere.
rm -rf /mnt/us/liberations/app
rmdir /mnt/us/liberations 2>/dev/null
mkdir -p /mnt/us/extensions/liberations
cp extensions/liberations/* /mnt/us/extensions/liberations/ || exit 1
# Copying it again makes the Kindle drop it from the library and index it afresh, so only copy it
# if it changed.
s=/mnt/us/documents/Liberations.sh
cmp -s documents/Liberations.sh $s || cp documents/Liberations.sh $s || exit 1
sh ./koreader.sh add
echo "Liberations is in your library."
[ -d /mnt/us/koreader ] || echo "Books open in KOReader, which isn't installed yet: kpm install koreader"
exit 0
