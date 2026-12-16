#!/bin/sh
# Builds everything and leaves in dist/ a package for KPM, and a zip to copy to a Kindle over USB.
set -eu
cd "$(dirname "$0")"
target=armv7-unknown-linux-musleabihf
# Without these, the paths of whoever builds it, user name and all, end up in the program.
cargo build --release --target $target --config "target.$target.rustflags=['--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo', '--remap-path-prefix=$(rustc --print sysroot)=/rust', '--remap-path-prefix=$HOME=/home']"
cargo build
version=$(target/debug/liberations version)
rm -rf build dist
usb=build/usb
app=$usb/liberations/app
mkdir -p $app/licences $usb/documents $usb/extensions/liberations dist
cp target/$target/release/liberations package/launch.sh package/koreader.sh package/uninstall.sh package/README.txt $app/
cp package/patches/2-liberations.lua $app/
cp -r package/liberations.koplugin $app/
rm -f $app/liberations.koplugin/liberations
cp LICENSE assets/fonts/OFL-* $app/licences/
cargo metadata --format-version 1 --filter-platform $target | python3 -I tools/licences.py > $app/licences/libraries.txt
cat $app/liberations $app/*.lua $app/liberations.koplugin/* | sha256sum | cut -c1-16 > $app/BUILD

target/debug/liberations icon build/icon.png
awk -v icon="$(base64 -w0 build/icon.png)" '{ i = index($0, "@ICON@"); if (i) $0 = substr($0, 1, i - 1) icon; print }' package/scriptlet.sh > $usb/documents/Liberations.sh
sed "s/@VERSION@/$version/" package/kual/config.xml > $usb/extensions/liberations/config.xml
cp package/kual/menu.json package/open.sh $usb/extensions/liberations/
chmod 755 $app/*.sh $app/liberations $usb/documents/*.sh $usb/extensions/liberations/open.sh
(cd $usb && bsdtar -a -cf "../../dist/liberations_${version}_usb.zip" *)

# KPM unpacks this into its own folder, and install.sh puts the rest where it goes.
kpm=build/kpm
cp -r $app $kpm
cp -r $usb/documents $usb/extensions $kpm/
install -m 755 package/install.sh $kpm/
# No list of platforms means all of them. KPM leaves out a package whose list it doesn't match
# without a word.
cat > $kpm/manifest.json <<M
{
  "manifest_version": 2,
  "id": "liberations",
  "name": "Liberations",
  "author": "awkgnu",
  "description": "Borrow, renew and return library books, and read them in KOReader.",
  "version": [$(echo "$version" | tr . ,)],
  "dependencies": [],
  "supported_platforms": null
}
M
(cd $kpm && tar --owner=0 --group=0 -czf "../../dist/liberations_${version}.kpkg" *)
ls -l dist
