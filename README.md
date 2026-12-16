# Liberations

Library loans on jailbroken Kindles: find a book, borrow it, renew it and return it, all on the Kindle.
Books open in [KOReader](https://koreader.rocks).

It works with libraries that use BorrowBox. Other services are planned.

## Install

You need a jailbroken Kindle with KPM, and KOReader. Over SSH, or in kterm on the Kindle:

```sh
/var/local/kmc/bin/kpm add-repo https://0bsidiansn0w.github.io/ididathing/manifest.v2.json
/var/local/kmc/bin/kpm update
/var/local/kmc/bin/kpm install liberations
```

Then open Liberations from the Kindle's library, from KUAL, or from **Library** in KOReader's menu, and sign in
with your library card.

It has been tested on an emulated Kindle (KT4) with real loans, and not yet on a real one.

## How loans work

Loans stay loans. A book is stored as the library sent it, still locked to the Kindle that borrowed it. While
it's being read, a copy is unlocked in memory and never saved. After the due date it no longer opens.

Your card number and PIN are kept on the Kindle so that it can sign in again, unencrypted but readable only by
root. Removing Liberations deletes them. Return your books first: once downloaded, they can only be returned
from that Kindle.

## Build

`./package.sh` needs Rust, the `armv7-unknown-linux-musleabihf` target and Zig, and leaves a KPM package and a
zip for USB in `dist/`. `cargo test` and `tests/koreader/run.sh` run the tests.

## Credit

The way Adobe's loans are locked was learned from
[acsm.koplugin](https://github.com/kaikozlov/acsm.koplugin) (MIT). The typefaces are under the SIL Open Font
License; their licences are in `assets/fonts`.

## Licence

[MIT](LICENSE). The fonts and libraries it includes keep their own licences, which are in the package's
`licences` folder.
