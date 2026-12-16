# Liberations

Library loans on jailbroken Kindles: borrow, renew and return, read in KOReader. Rust, plus a small Lua
plugin. BorrowBox first, then other services. Looks like Jellied Eel (`../jellied-eel`), whose drawing
code, themes, storage guard and packaging are to be reused.

## Decisions

- **Loans stay loans.** A `.loan` is the book as the server sent it, still encrypted. Only a copy in
  memory is ever readable, and nothing unlocks after the end date. Never write a readable copy to storage.
- Libby: no disguising the app and no cracking OverDrive's request signing. Either its official API, or
  the user downloads the `.acsm` and the app takes it from there.
- Auto-renew is off by default. Audiobooks are not in the first version.
- With real accounts: only unpopular books with nobody waiting, returned afterwards.
- Use kindlemodding.org for anything about the Kindle.

- It's public at `github.com/0bsidianSn0w/liberations`. Never name the user's own library in here or in tests.
  Forgejo's older history does, so GitHub has its own branch: cherry-pick new commits from `main` onto
  `github`, then `git push github github:main`.
- Released through `../ididathing`, the user's KPM repository.

## Layout

- `src/`: `unlock` ties together `epub`, `rights`, `identity`, `clock` and `ram`. `adobe/` registers the
  Kindle and fetches and returns loans. `borrowbox` is the first library service, dealing in the types in
  `library`, with sign-ins kept by `cards`. The program answers in JSON; run it without arguments for the commands.
- `shelf` is what people do with their books (sign in, search, borrow, download, renew, return). Both the app
  and the plugin go through it, so they share cards and downloads.
- `src/app/`: the app for the Kindle's home screen. One thread owns `App`; slow work goes through `work` or
  `wait` and comes back as a `Msg`. `gfx`, `look` and the window come from Jellied Eel. Books are opened by
  becoming KOReader. `liberations mockups DIR` draws every page.
- `package/liberations.koplugin/`: KOReader's plugin. `liberations_library.lua` only asks the program for
  things and shows the answers. The program may sit beside `main.lua`; otherwise it uses the app's.
- `package/`: `launch.sh` opens the app, for both the library entry (`scriptlet.sh`) and KUAL (`kual/`). It runs
  from `/var/tmp`, and adds the plugin and `patches/` to KOReader when the version changes.
- `./package.sh` builds `dist/liberations_VERSION.kpkg` for KPM, and `…_usb.zip` to be copied onto the Kindle.
  The app ends up in KPM's folder or in `/mnt/us/liberations/app`, so scripts look in both.
- `cargo test`, and `tests/koreader/run.sh` for the plugin against stand-ins for KOReader.
- `cargo run --example make_test_loan -- HOME LOAN SECONDS_LEFT` makes a pretend loan.
- `cargo build --release --target armv7-unknown-linux-musleabihf` builds for the Kindle.
- Test device and emulator: as in `../jellied-eel/CLAUDE.md`.

## Learned

- KOReader's engine writes book text to a disk cache. `cre.initCache` can be called again to move it, so
  `liberations_document.lua` points it at memory, and back only after the book has closed.
- The Kindle's `/dev/shm` claims more room than there is memory, so `ram.rs` also reads `/proc/meminfo`.
- The end date isn't checked against its signature, and the key is only protected by file permissions.
  It keeps honest people honest, no more.
- An `.acsm` runs out a few hours after it's downloaded, so get a fresh one each time (from kidshelf).

- The emulator (`kt4`) has internet through its Wi-Fi. `./eink run kt4 --qmp-socket --serial-socket`, without
  `--headless`, opens it in a window. `kt4-eel` beside it belongs to Jellied Eel.
- To try the screens without a card, swap the program on the emulator for a script with made-up answers.

- KOReader's plugins all share one set of module names, so ours start with `liberations_`.
- Tried in real KOReader v2026.07.1 on the emulator: opening, page turns, cover and title, starting with a
  loan, closing when it ends, refusing an ended one, and no readable text left on storage.
- On the emulator, KOReader asks to restart after being killed. Tap Ignore (187, 471) and carry on.
- Adobe: one anonymous registration for development is in `~/.local/share/liberations-dev`. Reuse it
  (`LIBERATIONS_HOME`), as Adobe limits them. It must never be committed.
- Adobe's free sample books test the whole path: Sherlock Holmes (EPUB) is
  `https://contentserver.adobe.com/fulfillment/URLLink.acsm?action=free&ordersource=operator&resid=urn%3Auuid%3A723caf6a-0e27-44be-8733-904cede39cd2`.
- Tried with a real card: borrow, download, read, renew, return. A returned book may only
  be lent again after midnight.
- A renewed loan's licence has a `display` permission and a loan number for each period, so the latest end
  date counts and every loan number is returned.
- Adobe's answers carry `notify` messages. Their `body` has to be passed on, signed, or BorrowBox never hears
  that a book came back. acsm.koplugin leaves it out. The reply to one isn't XML.
- Adobe registers and lends to the app under its own name, so there's no need to claim to be Adobe Digital
  Editions as other tools do. BorrowBox accepts its own name too.
- BorrowBox: `kidshelf` on GitHub maps its web service but has no licence, so take facts from it, never code.
  The website's own scripts (`/_next/static/…`) are the better source.
- BorrowBox renewals are `PUT /api/v1/loans/{id}?currentEndDate=ms` while `renewalsLeft` > 0, and the book
  must then be downloaded again for its new end date.
- Once a BorrowBox book has been downloaded through Adobe, only Adobe can return it (`return`, not `cancel`).
- The live search test is `cargo test --test borrowbox -- --ignored`.
- KOReader on the emulator stops answering after about 15 minutes idle, asking about the battery in a loop.
  Restart it.

- KUAL closes as it starts something, which brings the home screen back, so `launch.sh kual` waits 2 seconds.
  KUAL itself isn't on the emulator; its way of starting things was imitated, as user `framework`.
- Don't kill KOReader on the emulator: the Kindle's home screen crashes. Use its own Exit.
- `kpm` only runs as root, and KUAL may not be, so `open.sh` starts the app's own script instead.
- KPM can be tested without a server: `add-repo file:///…/manifest.v2.json`.
- KPM only looks for upgrades in the repository a package came from. `url` in a manifest may be a full address.
- The uninstaller deletes `cards.json`. On the emulator, set `/var/local/liberations` aside first.

## Credit

The ADEPT format was learned from kaikozlov/acsm.koplugin (MIT). Include its licence if code is ported.
