#!/bin/sh
# Builds everything and leaves a zip in dist/ to copy to a Kindle.
set -eu
cd "$(dirname "$0")"
target=armv7-unknown-linux-musleabihf
# Without these, the paths of whoever builds it, user name and all, end up in the program.
cargo build --release --target $target --config "target.$target.rustflags=['--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo', '--remap-path-prefix=$(rustc --print sysroot)=/rust', '--remap-path-prefix=$HOME=/home']"
cargo build
version=$(target/debug/liberations version)
rm -rf build dist
app=build/liberations/app
mkdir -p $app/licences build/documents build/extensions/liberations dist
cp target/$target/release/liberations package/launch.sh package/koreader.sh package/uninstall.sh package/README.txt $app/
cp package/patches/2-liberations.lua $app/
cp -r package/liberations.koplugin $app/
rm -f $app/liberations.koplugin/liberations
cp assets/fonts/OFL-* $app/licences/
cat $app/liberations $app/*.lua $app/liberations.koplugin/* | sha256sum | cut -c1-16 > $app/BUILD

target/debug/liberations icon build/icon.png
awk -v icon="$(base64 -w0 build/icon.png)" '{ i = index($0, "@ICON@"); if (i) $0 = substr($0, 1, i - 1) icon; print }' package/scriptlet.sh > build/documents/Liberations.sh
rm build/icon.png
sed "s/@VERSION@/$version/" package/kual/config.xml > build/extensions/liberations/config.xml
cp package/kual/menu.json build/extensions/liberations/
chmod 755 $app/*.sh $app/liberations build/documents/Liberations.sh
(cd build && bsdtar -a -cf "../dist/liberations_${version}.zip" *)
ls -l dist
