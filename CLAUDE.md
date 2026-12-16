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

## Layout

- `src/`: `unlock` ties together `epub`, `rights`, `identity`, `clock` and `ram`. The program answers in JSON.
- `package/liberations.koplugin/`: the program goes beside `main.lua` in here. `package/patches/` goes in
  `koreader/patches`, and lets KOReader start with a loan.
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

- KOReader's plugins all share one set of module names, so ours start with `liberations_`.
- Tried in real KOReader v2026.07.1 on the emulator: opening, page turns, cover and title, starting with a
  loan, closing when it ends, refusing an ended one, and no readable text left on storage.
- On the emulator, killing KOReader makes it ask to restart next time. Remove `/var/tmp/koreader.sh` first.

## Credit

The ADEPT format was learned from kaikozlov/acsm.koplugin (MIT). Include its licence if code is ported.
