mod common;

use common::{PICTURE, SECRET, chapter, identity, loan};
use liberations::{Error, ram::Ram, unlock};
use std::{
    fs,
    io::Read,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{self, Command},
    time::{SystemTime, UNIX_EPOCH},
};
use tempfile::TempDir;

struct Kindle {
    _dir: TempDir,
    home: PathBuf,
    ram: PathBuf,
    loan: PathBuf,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

/// A stand-in Kindle with one loan, which ends `left` seconds from now.
fn kindle(left: i64) -> Kindle {
    let dir = tempfile::tempdir_in("/dev/shm").unwrap();
    let [home, ram, file] =
        ["home", "ram", "It's a \"test\" loan.loan"].map(|n| dir.path().join(n));
    let me = identity();
    me.save(&home).unwrap();
    loan(&file, &me, now() + left);
    Kindle {
        _dir: dir,
        home,
        ram,
        loan: file,
    }
}

fn open(k: &Kindle) -> liberations::Result<unlock::Unlocked> {
    unlock::unlock(&k.home, &Ram::open(&k.ram).unwrap(), process::id(), &k.loan)
}

fn read(book: &Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(fs::File::open(book).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name(name)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

fn folders(k: &Kindle) -> usize {
    fs::read_dir(&k.ram).unwrap().count()
}

#[test]
fn a_current_loan_opens() {
    let k = kindle(60);
    let before = fs::read(&k.loan).unwrap();
    let open = open(&k).unwrap();
    assert_eq!(read(&open.book, "OEBPS/chapter3.xhtml"), chapter(3));
    assert_eq!(read(&open.book, "OEBPS/cover.svg"), PICTURE);

    let zip = zip::ZipArchive::new(fs::File::open(&open.book).unwrap()).unwrap();
    let names: Vec<_> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
    assert!(names.iter().any(|n| n == "mimetype"));
    assert!(
        !names
            .iter()
            .any(|n| n == "META-INF/rights.xml" || n == "META-INF/encryption.xml")
    );

    // The loan itself is untouched, and still unreadable.
    assert_eq!(fs::read(&k.loan).unwrap(), before);
    assert!(!before.windows(SECRET.len()).any(|w| w == SECRET.as_bytes()));
}

#[test]
fn only_the_owner_can_read_the_copy_or_the_key() {
    let k = kindle(60);
    let open = open(&k).unwrap();
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&k.ram), 0o700);
    assert_eq!(mode(&open.folder), 0o700);
    assert_eq!(mode(&open.book), 0o600);
    assert_eq!(mode(&k.home.join("identity.json")), 0o600);
}

#[test]
fn an_ended_loan_stays_locked() {
    let k = kindle(-1);
    assert!(matches!(open(&k), Err(Error::Ended)));
    assert_eq!(folders(&k), 0);
    assert!(unlock::status(&k.home, &k.loan).unwrap().ended);
}

#[test]
fn turning_the_clock_back_does_not_bring_a_loan_back() {
    let k = kindle(60);
    open(&k).unwrap();
    fs::write(k.home.join("latest-time"), (now() + 61).to_string()).unwrap();
    assert!(matches!(open(&k), Err(Error::Ended)));
}

#[test]
fn another_devices_loan_stays_locked() {
    let k = kindle(60);
    // The same user with a different key, then a different user.
    let mut other = identity();
    other.save(&k.home).unwrap();
    assert!(matches!(open(&k), Err(Error::WrongDevice)));
    other.user = "urn:uuid:someone-else".into();
    other.save(&k.home).unwrap();
    assert!(matches!(open(&k), Err(Error::WrongDevice)));
    fs::remove_file(k.home.join("identity.json")).unwrap();
    assert!(matches!(open(&k), Err(Error::NotSetUp)));
}

#[test]
fn a_damaged_loan_leaves_nothing_behind() {
    let k = kindle(60);
    let mut bytes = fs::read(&k.loan).unwrap();
    let at = bytes
        .windows(19)
        .position(|w| w == b"OEBPS/chapter6.xhtm")
        .unwrap()
        + 40;
    bytes[at..at + 400].fill(0);
    fs::write(&k.loan, bytes).unwrap();
    assert!(matches!(open(&k), Err(Error::Damaged(_))));
    assert_eq!(folders(&k), 0);

    fs::write(&k.loan, b"not a book").unwrap();
    assert!(matches!(open(&k), Err(Error::Damaged(_))));
}

#[test]
fn copies_left_by_a_crash_are_cleared() {
    let k = kindle(60);
    let in_use = open(&k).unwrap().folder;
    let mut gone = Command::new("true").spawn().unwrap();
    gone.wait().unwrap();
    let left = k.ram.join(format!("{}-abc", gone.id()));
    fs::create_dir(&left).unwrap();
    open(&k).unwrap();
    assert!(in_use.exists());
    assert!(!left.exists());
}

#[test]
fn lock_removes_only_our_own_folders() {
    let k = kindle(60);
    let ram = Ram::open(&k.ram).unwrap();
    let folder = open(&k).unwrap().folder;
    for other in [
        k.home.as_path(),
        &k.ram,
        &k.ram.join("../home"),
        Path::new("/"),
    ] {
        assert!(ram.remove(other).is_err(), "{other:?}");
    }
    assert!(k.home.exists());
    ram.remove(&folder).unwrap();
    assert!(!folder.exists());
    ram.remove(&folder).unwrap();
}

#[test]
fn the_program_answers_in_json() {
    let k = kindle(60);
    let run = |args: &[&std::ffi::OsStr]| {
        let out = Command::new(env!("CARGO_BIN_EXE_liberations"))
            .args(args)
            .env("LIBERATIONS_HOME", &k.home)
            .env("LIBERATIONS_RAM", &k.ram)
            .output()
            .unwrap();
        (
            out.status.code(),
            serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap_or_default(),
        )
    };
    let me = process::id().to_string();
    let (code, open) = run(&["unlock".as_ref(), me.as_ref(), k.loan.as_ref()]);
    assert_eq!(code, Some(0));
    let folder = open["folder"].as_str().unwrap();
    assert!(Path::new(folder).exists());
    assert_eq!(run(&["lock".as_ref(), folder.as_ref()]).0, Some(0));
    assert!(!Path::new(folder).exists());

    let (code, missing) = run(&["status".as_ref(), "/nowhere.loan".as_ref()]);
    assert_eq!((code, missing["error"].as_str()), (Some(1), Some("io")));
    assert_eq!(run(&["unlock".as_ref()]).0, Some(2));
}
