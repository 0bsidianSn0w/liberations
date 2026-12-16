//! The window, talked to over plain X11 so that nothing on the Kindle has to match. As in
//! Jellied Eel.

use super::{App, Msg};
use liberations::shelf::Shelf;
use rustix::fs::{FlockOperation, flock};
use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions, Permissions},
    io::{Read, Write},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{Sender, channel},
    },
    time::Duration,
};
use x11rb::{
    connection::{Connection, RequestConnection},
    protocol::{Event, xproto::*},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

const SOCKET: &str = "/var/tmp/liberations.sock";
const LOCK: &str = "/var/tmp/liberations.lock";
/// The Kindle's window manager reads a window's title to decide what to do with it. This is an
/// app, below the bar with the clock and battery.
const TITLE: &[u8] = b"L:A_N:application_PC:T_ID:org.liberations.app";
/// Nobody is slower than this to say what they want.
const PATIENCE: Duration = Duration::from_secs(2);

struct Window {
    x: Arc<RustConnection>,
    win: u32,
    gc: u32,
    depth: u8,
    bits: u8,
    pad: u8,
    /// What is on the screen now, so that only what changed is sent.
    last: Vec<u8>,
    size: (u32, u32),
    shown: bool,
    /// What a window manager sends to ask a window to close.
    delete: u32,
}

impl Window {
    fn open(real: bool) -> Result<Window, String> {
        let e = |_| "Can't open a window.".to_string();
        let (x, n) =
            RustConnection::connect(if std::env::var_os("DISPLAY").is_none() { Some(":0") } else { None })
                .map_err(|_| "There's no screen to show a window on.")?;
        let s = &x.setup().roots[n];
        let (depth, root) = (s.root_depth, s.root);
        let f = x
            .setup()
            .pixmap_formats
            .iter()
            .find(|f| f.depth == depth)
            .ok_or("This screen isn't one I know how to draw on.")?;
        let (bits, pad) = (f.bits_per_pixel, f.scanline_pad);
        let mut size = (s.width_in_pixels as u32, s.height_in_pixels as u32);
        if !real {
            size = std::env::var("LIBERATIONS_SIZE")
                .ok()
                .and_then(|v| v.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))))
                .unwrap_or((600, 800));
        }
        let (win, gc) = (
            x.generate_id().map_err(|_| "Can't open a window.")?,
            x.generate_id().map_err(|_| "Can't open a window.")?,
        );
        let aux = CreateWindowAux::new().background_pixel(s.white_pixel).event_mask(
            EventMask::EXPOSURE
                | EventMask::BUTTON_PRESS
                | EventMask::BUTTON_RELEASE
                | EventMask::STRUCTURE_NOTIFY,
        );
        x.create_window(
            depth,
            win,
            root,
            0,
            0,
            size.0 as u16,
            size.1 as u16,
            0,
            WindowClass::INPUT_OUTPUT,
            s.root_visual,
            &aux,
        )
        .map_err(e)?;
        x.create_gc(gc, win, &CreateGCAux::new()).map_err(e)?;
        let atom = |n: &[u8]| x.intern_atom(false, n).ok().and_then(|c| c.reply().ok()).map_or(0, |r| r.atom);
        let (protocols, delete) = (atom(b"WM_PROTOCOLS"), atom(b"WM_DELETE_WINDOW"));
        let w =
            Window { x: Arc::new(x), win, gc, depth, bits, pad, last: vec![], size, shown: false, delete };
        w.name()?;
        if !real {
            w.x.change_property8(
                PropMode::REPLACE,
                w.win,
                AtomEnum::WM_CLASS,
                AtomEnum::STRING,
                b"liberations\0liberations\0",
            )
            .map_err(|_| "Can't open a window.")?;
        }
        // So that a window manager asks us to close in place of killing us.
        if protocols != 0 && delete != 0 {
            let _ = w.x.change_property32(PropMode::REPLACE, w.win, protocols, AtomEnum::ATOM, &[delete]);
        }
        Ok(w)
    }

    fn name(&self) -> Result<(), String> {
        self.x
            .change_property8(PropMode::REPLACE, self.win, AtomEnum::WM_NAME, AtomEnum::STRING, TITLE)
            .map_err(|_| "Can't open a window.".to_string())?;
        let _ = self.x.flush();
        Ok(())
    }

    fn set_shown(&mut self, on: bool) {
        if on != self.shown {
            let _ = if on { self.x.map_window(self.win) } else { self.x.unmap_window(self.win) };
            let _ = self.x.flush();
            self.shown = on;
            self.last.clear();
        }
    }

    /// Puts a frame up, in bands that cover only the lines that changed. On e-ink every
    /// touched line is a visible flicker.
    fn show(&mut self, grey: &[u8], w: usize, h: usize) {
        let full = self.last.len() != grey.len();
        let mut y = 0;
        while y < h {
            let same = |r: usize| !full && grey[r * w..(r + 1) * w] == self.last[r * w..(r + 1) * w];
            if same(y) {
                y += 1;
                continue;
            }
            let (from, mut to) = (y, y + 1);
            let mut r = y + 1;
            // Bands that are close together go as one.
            while r < h && r < to + 16 {
                if !same(r) {
                    to = r + 1;
                }
                r += 1;
            }
            y = to;
            let (mut a, mut b) = (0, w);
            if !full {
                let rows = || (from..to).map(|r| (&grey[r * w..(r + 1) * w], &self.last[r * w..(r + 1) * w]));
                a = rows().filter_map(|(n, o)| n.iter().zip(o).position(|(p, q)| p != q)).min().unwrap_or(0);
                b = rows()
                    .filter_map(|(n, o)| n.iter().zip(o).rposition(|(p, q)| p != q))
                    .max()
                    .map_or(w, |x| x + 1);
            }
            self.put(grey, w, [a, from, b, to]);
        }
        let _ = self.x.flush();
        self.last = grey.to_vec();
    }

    fn put(&self, grey: &[u8], w: usize, [x0, y0, x1, y1]: [usize; 4]) {
        let line = ((x1 - x0) * self.bits as usize).div_ceil(self.pad as usize) * self.pad as usize / 8;
        let most = (self.x.maximum_request_bytes().min(1 << 20) - 64) / line;
        for top in (y0..y1).step_by(most.max(1)) {
            let end = (top + most.max(1)).min(y1);
            let mut data = Vec::with_capacity(line * (end - top));
            for r in top..end {
                let start = data.len();
                for &g in &grey[r * w + x0..r * w + x1] {
                    match self.bits {
                        8 => data.push(g),
                        16 => {
                            let v = ((g as u16 >> 3) << 11) | ((g as u16 >> 2) << 5) | (g as u16 >> 3);
                            data.extend(v.to_ne_bytes());
                        }
                        24 => data.extend([g; 3]),
                        _ => data.extend([g, g, g, 255]),
                    }
                }
                data.resize(start + line, 0);
            }
            let _ = self.x.put_image(
                ImageFormat::Z_PIXMAP,
                self.win,
                self.gc,
                (x1 - x0) as u16,
                (end - top) as u16,
                x0 as i16,
                top as i16,
                0,
                self.depth,
                &data,
            );
        }
    }
}

/// Asks a running one for something.
fn ask(line: &str) -> Option<UnixStream> {
    let mut s = UnixStream::connect(SOCKET).ok()?;
    s.write_all(format!("{line}\n").as_bytes()).ok()?;
    Some(s)
}

/// Holds the right to be the only one running until the program ends. The socket alone isn't
/// enough: two started at the same moment would both find nobody listening.
fn only_one() -> Option<File> {
    let file = OpenOptions::new().write(true).create(true).truncate(false).open(LOCK).ok()?;
    flock(&file, FlockOperation::NonBlockingLockExclusive).ok().map(|()| file)
}

/// The last one to ask to see the window. It waits until the window closes, because the Kindle
/// puts its home screen in front as soon as whatever it launched has ended.
type Waiting = Arc<Mutex<Option<UnixStream>>>;

/// Shows the app until it's closed, or brings back one that is already running. If a book was
/// chosen, this becomes KOReader.
pub fn run(shelf: Shelf) -> Result<(), String> {
    // A folder on the USB drive would stop it being unmounted.
    let _ = std::env::set_current_dir("/");
    for _ in 0..100 {
        if let Some(mut s) = ask("show") {
            let mut book = vec![];
            let _ = s.read_to_end(&mut book);
            return if book.is_empty() {
                Ok(())
            } else {
                Err(read(&PathBuf::from(OsString::from_vec(book))))
            };
        }
        if let Some(_lock) = only_one() {
            return match show(shelf)? {
                Some(book) => Err(read(&book)),
                None => Ok(()),
            };
        }
        // One that is still starting, or still closing, gets a few seconds.
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("Liberations is already running, but isn't answering.".into())
}

/// Returns the book to read, if this is the one to open it.
fn show(shelf: Shelf) -> Result<Option<PathBuf>, String> {
    let real = Path::new("/mnt/us").is_dir();
    let mut win = Window::open(real)?;
    let (tx, rx) = channel();
    let mut app = App::new(shelf, win.size, tx.clone());
    let waiting = Waiting::default();
    let _ = fs::remove_file(SOCKET);
    if let Ok(l) = UnixListener::bind(SOCKET) {
        let _ = fs::set_permissions(SOCKET, Permissions::from_mode(0o600));
        let (tx, waiting) = (tx.clone(), waiting.clone());
        std::thread::spawn(move || listen(l, tx, waiting));
    }
    let (x, far, delete) = (win.x.clone(), win.size.0 as i32 / 8, win.delete);
    std::thread::spawn(move || events(&x, far, delete, &tx));

    win.set_shown(true);
    while !app.quit {
        let Ok(first) = rx.recv() else { break };
        // Everything that is waiting is dealt with before drawing once.
        for m in std::iter::once(first).chain(std::iter::from_fn(|| rx.try_recv().ok())).take(200) {
            match m {
                // The server has lost what was there.
                Msg::Paint => win.last.clear(),
                // The Kindle's window manager only brings a window to the front as it opens.
                Msg::Show => win.set_shown(false),
                _ => {}
            }
            app.handle(m);
        }
        win.set_shown(true);
        if app.dirty && !app.quit {
            app.draw();
            win.show(&app.c.grey(), app.c.map.width() as usize, app.c.map.height() as usize);
        }
    }
    let book = app.read.take();
    if real && book.is_none() {
        let _ = Command::new("lipc-set-prop")
            .args(["-s", "com.lab126.appmgrd", "start", "app://com.lab126.booklet.home"])
            .status();
    }
    win.set_shown(false);
    let _ = fs::remove_file(SOCKET);
    // KOReader has to be started by whoever the Kindle thinks is running. If that is the one
    // waiting here, it gets the book.
    if let Some(mut s) = waiting.lock().unwrap().take() {
        let bytes = book.as_ref().map_or(&[][..], |b| b.as_os_str().as_bytes());
        if s.write_all(bytes).is_ok() {
            return Ok(None);
        }
    }
    Ok(book)
}

fn listen(l: UnixListener, tx: Sender<Msg>, waiting: Waiting) {
    for mut s in l.incoming().flatten() {
        let _ = s.set_read_timeout(Some(PATIENCE));
        let mut asked = [0; 5];
        if s.read_exact(&mut asked).is_err() {
            continue;
        }
        let m = match &asked {
            b"show\n" => {
                // Replacing it lets the one before go.
                *waiting.lock().unwrap() = Some(s);
                Msg::Show
            }
            b"quit\n" => Msg::Quit,
            _ => continue,
        };
        if tx.send(m).is_err() {
            return;
        }
    }
}

/// Turns what happens to the window into messages. A finger that moves `far` is a swipe.
fn events(x: &RustConnection, far: i32, delete: u32, tx: &Sender<Msg>) {
    let mut down = None;
    while let Ok(e) = x.wait_for_event() {
        let m = match e {
            Event::Expose(e) if e.count == 0 => Msg::Paint,
            Event::ConfigureNotify(c) => Msg::Size(c.width as u32, c.height as u32),
            // The Kindle's touch system sends others, which don't mean "close".
            Event::ClientMessage(c) if c.data.as_data32()[0] == delete => Msg::Quit,
            Event::ButtonPress(b) if b.detail == 1 => {
                down = Some((b.event_x as i32, b.event_y as i32));
                continue;
            }
            Event::ButtonRelease(b) if b.detail == 1 => {
                let Some((x0, y0)) = down.take() else { continue };
                let (dx, dy) = (b.event_x as i32 - x0, b.event_y as i32 - y0);
                match (dx.abs() > far, dy.abs() > far) {
                    (false, false) => Msg::Tap(x0 as f32, y0 as f32),
                    // Like turning a page, or like scrolling.
                    _ => Msg::Swipe(if dx.abs() > dy.abs() { -dx.signum() } else { -dy.signum() }),
                }
            }
            _ => continue,
        };
        if tx.send(m).is_err() {
            return;
        }
    }
    let _ = tx.send(Msg::Quit);
}

/// KOReader's start script, if it's installed.
pub fn koreader() -> Option<PathBuf> {
    let folder = std::env::var_os("KOREADER_DIR").map_or_else(|| "/mnt/us/koreader".into(), PathBuf::from);
    Some(folder.join("koreader.sh")).filter(|f| f.exists())
}

/// Becomes KOReader with a book open. Only returns if that goes wrong.
fn read(book: &Path) -> String {
    let Some(script) = koreader() else { return "KOReader isn't installed.".into() };
    // "--kual" makes it wait for the home screen to settle, and "--asap" skips its own splash.
    let e = Command::new("sh").arg(script).args(["--kual", "--asap"]).arg(book).stdin(Stdio::null()).exec();
    format!("KOReader won't start: {e}")
}

/// Asks a running one to close, for when the app is updated.
pub fn stop() {
    if ask("quit").is_some() {
        for _ in 0..50 {
            if !Path::new(SOCKET).exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
