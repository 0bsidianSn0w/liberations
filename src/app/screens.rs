//! The pages. Each takes plain data and draws it, returning what can be tapped.

use super::{gfx::*, look::*};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tap {
    Tab(usize),
    Back,
    Exit,
    /// One of the borrowed books, then one of those found.
    Loan(usize),
    Found(usize),
    Card(usize),
    AddCard,
    Look(Look),
    Search,
    Page(i32),
    Read,
    Renew,
    Return,
    GiveBack,
    Borrow,
    Hold,
    SignOut,
    Key(char),
    Shift,
    Symbols,
    Rub,
    Peek,
    Done,
    /// The notice itself, to put it away. Anything else that's tapped does that as well.
    Dismiss,
}

pub type Hits = Vec<([f32; 4], Tap)>;

pub const TABS: [&str; 3] = ["My books", "Find", "Settings"];
const M: f32 = 34.0;
const TAB_BAR: f32 = 64.0;
const COVER: [f32; 2] = [52.0, 76.0];

/// A picture, if there is one yet.
pub type Art = Option<Arc<Image>>;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Keys {
    #[default]
    Small,
    Big,
    Signs,
}

#[derive(Clone, Copy)]
pub enum Place {
    AboveTabs,
    AboveKeyboard,
    Bottom,
}

pub enum Line {
    Section(String),
    Row(Row),
}

#[derive(Default)]
pub struct Row {
    pub title: String,
    pub sub: String,
    pub right: String,
    /// Books have pictures; settings don't.
    pub cover: Option<Art>,
    pub ticked: bool,
    pub tap: Option<Tap>,
}

impl Line {
    fn height(&self) -> f32 {
        match self {
            Line::Section(_) => 44.0,
            Line::Row(Row { cover: Some(_), .. }) => 96.0,
            Line::Row(_) => 64.0,
        }
    }
}

/// A book on a page of its own.
pub struct Detail {
    pub title: String,
    pub author: String,
    pub series: String,
    /// What matters most about it now, such as how long is left, then anything else.
    pub state: String,
    pub notes: Vec<String>,
    pub cover: Art,
}

pub struct Typing<'a> {
    pub title: &'a str,
    pub hint: &'a str,
    pub text: &'a str,
    pub keys: Keys,
    /// For PINs: whether it's shown as dots.
    pub hidden: Option<bool>,
    pub done: &'a str,
}

pub struct Ui<'a> {
    pub c: &'a mut Canvas,
    pub f: &'a Fonts,
    pub look: Look,
    pub hits: Hits,
}

impl Ui<'_> {
    fn text(&mut self, t: Type, x: f32, y: f32, align: Align, g: u8, s: &str) {
        self.c.text(self.f, t, x, y, align, g, s);
    }

    /// Text in a paragraph. Returns the baseline of the line after it.
    fn lines(&mut self, t: Type, [x, y, w]: [f32; 3], gap: f32, g: u8, most: usize, s: &str) -> f32 {
        let lines = self.c.wrap(self.f, t, s, w, most);
        for (i, line) in lines.iter().enumerate() {
            self.text(t, x, y + i as f32 * gap, Align::Left, g, line);
        }
        y + lines.len() as f32 * gap
    }

    /// A cover, or the first letter of the title until there is one.
    fn art(&mut self, art: &Art, title: &str, [x, y, w, h]: [f32; 4], grand: bool) {
        if let Some(i) = art {
            return self.look.cover(self.c, i, x, y, w, h, grand);
        }
        let blank = Image { w: 2, h: 2, px: vec![WASH; 4] };
        self.look.cover(self.c, &blank, x, y, w, h, grand);
        let first = title.trim_start_matches("The ").chars().find(|c| c.is_alphanumeric()).unwrap_or('?');
        let t = Type { track: 0.0, ..self.look.heading(w * 0.6) };
        self.text(
            t,
            x + w / 2.0,
            y + h / 2.0 + w * 0.2,
            Align::Center,
            SOFT,
            &first.to_uppercase().to_string(),
        );
    }

    /// The top of a main page. Returns the y below it.
    pub fn top(&mut self, title: &str) -> f32 {
        self.c.clear(PAPER);
        let y = self.look.header(self.c, self.f, title);
        let x = if self.look == Look::Quiet { self.c.w - 84.0 } else { M + 10.0 };
        draw_icon(self.c, Icon::Exit, x, 41.0, 11.0, INK);
        self.text(self.look.body(17.0), x + 18.0, 47.0, Align::Left, INK, "Exit");
        self.hits.push(([x - 30.0, 0.0, 114.0, 72.0], Tap::Exit));
        y
    }

    /// The top of a page reached from another.
    fn sub(&mut self, title: &str) -> f32 {
        let (l, w) = (self.look, self.c.w);
        self.c.clear(PAPER);
        draw_icon(self.c, Icon::Back, M + 6.0, 40.0, 13.0, INK);
        self.hits.push(([0.0, 0.0, 100.0, 78.0], Tap::Back));
        let s = if l == Look::Marble { title.to_uppercase() } else { title.into() };
        let t = l.heading(26.0);
        let s = self.c.fit(self.f, t, &s, w - 190.0);
        self.text(t, w / 2.0, 49.0, Align::Center, INK, &s);
        if l != Look::Quiet {
            self.c.hline(M, 74.0, w - M * 2.0, 1.0, FAINT);
        }
        84.0
    }

    pub fn tabs(&mut self, on: usize) {
        for (i, r) in self.look.tabs(self.c, self.f, &TABS, on).into_iter().enumerate() {
            self.hits.push((r, Tap::Tab(i)));
        }
    }

    pub fn search_box(&mut self, y: f32, words: &str) -> f32 {
        let w = self.c.w - M * 2.0;
        let r = match self.look {
            Look::Marble => 0.0,
            Look::Quiet => 10.0,
            Look::Nouveau => 26.0,
        };
        self.c.round_line(M, y, w, 52.0, r, 1.5, INK);
        draw_icon(self.c, Icon::Search, M + 28.0, y + 26.0, 11.0, INK);
        let (s, g) = if words.is_empty() { ("Title, author or series", SOFT) } else { (words, INK) };
        let t = self.look.body(20.0);
        let s = self.c.fit(self.f, t, s, w - 80.0);
        self.text(t, M + 54.0, y + 33.0, Align::Left, g, &s);
        self.hits.push(([M, y - 6.0, w, 64.0], Tap::Search));
        y + 64.0
    }

    /// Something to read in an otherwise empty page, and maybe something to do about it.
    pub fn message(&mut self, s: &str, button: Option<(&str, Tap)>) {
        let t = self.look.body(22.0);
        let mut y = self.c.h * 0.4;
        for line in self.c.wrap(self.f, t, s, self.c.w - 140.0, 5) {
            self.text(t, self.c.w / 2.0, y, Align::Center, INK, &line);
            y += 31.0;
        }
        if let Some((label, tap)) = button {
            self.button([M + 70.0, y + 14.0, self.c.w - (M + 70.0) * 2.0, 58.0], label, true, tap);
        }
    }

    fn button(&mut self, r: [f32; 4], label: &str, strong: bool, tap: Tap) {
        self.look.button(self.c, self.f, r, label, strong, false);
        self.hits.push((r, tap));
    }

    /// As much of a list as fits, a page at a time. Returns how many pages there are. `more` is
    /// whether the last page is followed by others that aren't here yet.
    pub fn list(&mut self, top: f32, lines: &[Line], page: usize, more: bool) -> usize {
        let foot = 46.0;
        let bottom = self.c.h - TAB_BAR - foot;
        let (mut pages, mut y) = (vec![0], top);
        for (i, line) in lines.iter().enumerate() {
            // A heading never ends a page.
            let next = matches!(line, Line::Section(_)).then(|| lines.get(i + 1)).flatten();
            if y + line.height() + next.map_or(0.0, Line::height) > bottom && i > 0 {
                pages.push(i);
                y = top;
            }
            y += line.height();
        }
        let page = page.min(pages.len() - 1);
        let end = pages.get(page + 1).copied().unwrap_or(lines.len());
        let mut y = top;
        for (i, line) in lines.iter().enumerate().take(end).skip(pages[page]) {
            let h = line.height();
            match line {
                Line::Section(s) => {
                    self.look.section(self.c, self.f, M, y + 30.0, self.c.w - M * 2.0, s);
                }
                Line::Row(r) => {
                    self.row(y, h, r);
                    if matches!(lines.get(i + 1), Some(Line::Row(_))) && i + 1 < end {
                        self.look.divider(self.c, M, y + h, self.c.w - M * 2.0);
                    }
                }
            }
            y += h;
        }
        if pages.len() > 1 || more {
            let (mid, y) = (self.c.w / 2.0, bottom + foot / 2.0);
            let of = if more { String::new() } else { format!(" of {}", pages.len()) };
            let label = format!("Page {}{of}", page + 1);
            self.text(self.look.body(18.0), mid, y + 6.0, Align::Center, SOFT, &label);
            for (on, icon, x, by) in [
                (page > 0, Icon::Back, mid - 110.0, -1),
                (page + 1 < pages.len() || more, Icon::Forward, mid + 110.0, 1),
            ] {
                draw_icon(self.c, icon, x, y, 10.0, if on { INK } else { RULE });
                if on {
                    self.hits.push(([x - 50.0, y - 28.0, 100.0, 52.0], Tap::Page(by)));
                }
            }
        }
        pages.len()
    }

    fn row(&mut self, y: f32, h: f32, r: &Row) {
        let l = self.look;
        let (mut x, mut right) = (M, self.c.w - M);
        if let Some(art) = &r.cover {
            let [w, tall] = COVER;
            self.art(art, &r.title, [x + 4.0, y + (h - tall) / 2.0, w, tall], false);
            x += w + 22.0;
        }
        if r.ticked {
            draw_icon(self.c, Icon::Check, right - 12.0, y + h / 2.0, 11.0, INK);
            right -= 40.0;
        }
        let t = l.body(18.0);
        if !r.right.is_empty() {
            self.text(t, right, y + h / 2.0 + 6.0, Align::Right, INK, &r.right);
            right -= self.c.width(self.f, t, &r.right) + 16.0;
        }
        // Titles in a series often differ only at the end, so books get a second line.
        let most = if r.cover.is_some() { 2 } else { 1 };
        let title = self.c.wrap(self.f, l.title(22.0), &r.title, right - x, most);
        let rest = if r.sub.is_empty() { 0.0 } else { 25.0 };
        let mut at = y + h / 2.0 + 8.0 - ((title.len() as f32 - 1.0) * 26.0 + rest) / 2.0;
        for line in &title {
            self.text(l.title(22.0), x, at, Align::Left, INK, line);
            at += 26.0;
        }
        let sub = self.c.fit(self.f, l.credit(18.0), &r.sub, right - x);
        self.text(l.credit(18.0), x, at - 1.0, Align::Left, SOFT, &sub);
        if let Some(tap) = r.tap {
            self.hits.push(([0.0, y, self.c.w, h], tap));
        }
    }

    pub fn book(&mut self, d: &Detail, buttons: &[(&str, Tap)]) {
        let l = self.look;
        let (w, h) = (self.c.w, self.c.h);
        let y = self.sub("") + 26.0;
        let (cw, ch) = (184.0, 276.0);
        self.art(&d.cover, &d.title, [M + 14.0, y, cw, ch], true);
        let x = M + cw + 48.0;
        let room = w - M - x;
        let mut at = self.lines(l.title(29.0), [x, y + 24.0, room], 34.0, INK, 4, &d.title) + 2.0;
        at = self.lines(l.credit(21.0), [x, at, room], 27.0, SOFT, 2, &d.author) + 2.0;
        self.lines(l.body(18.0), [x, at, room], 24.0, SOFT, 2, &d.series);
        let mut at = y + ch + 48.0;
        self.text(l.title(26.0), w / 2.0, at, Align::Center, INK, &d.state);
        for note in &d.notes {
            at += 29.0;
            let note = self.c.fit(self.f, l.body(19.0), note, w - M * 2.0);
            self.text(l.body(19.0), w / 2.0, at, Align::Center, SOFT, &note);
        }
        self.buttons(h - 22.0, buttons);
    }

    /// A question that has to be answered before anything else.
    pub fn question(&mut self, title: &str, words: &str, buttons: &[(&str, Tap)]) {
        let l = self.look;
        self.sub(title);
        let mut y = 190.0;
        for line in self.c.wrap(self.f, l.title(27.0), words, self.c.w - 110.0, 6) {
            self.text(l.title(27.0), self.c.w / 2.0, y, Align::Center, INK, &line);
            y += 36.0;
        }
        self.buttons(self.c.h - 60.0, buttons);
    }

    /// Buttons in a column that ends at `bottom`, the first being the one to press.
    fn buttons(&mut self, bottom: f32, buttons: &[(&str, Tap)]) {
        let each = 68.0;
        let mut y = bottom - each * buttons.len() as f32;
        for (i, (label, tap)) in buttons.iter().enumerate() {
            self.button([M + 40.0, y, self.c.w - (M + 40.0) * 2.0, 56.0], label, i == 0, *tap);
            y += each;
        }
    }

    pub fn keyboard(&mut self, t: &Typing) {
        let l = self.look;
        let (w, h) = (self.c.w, self.c.h);
        let y = self.sub(t.title) + 34.0;
        self.lines(l.credit(20.0), [M, y, w - M * 2.0], 27.0, SOFT, 5, t.hint);
        let key = 62.0;
        let top = h - key * 5.0 - 12.0;
        let y = top - 66.0;
        let mut room = w - M * 2.0;
        if let Some(hidden) = t.hidden {
            self.text(l.body(19.0), w - M, y + 20.0, Align::Right, INK, if hidden { "Show" } else { "Hide" });
            self.hits.push(([w - 110.0, y - 24.0, 110.0, 70.0], Tap::Peek));
            room -= 70.0;
        }
        let shown = if t.hidden == Some(true) { "•".repeat(t.text.chars().count()) } else { t.text.into() };
        // The end is what is being typed, so that is the part kept in view.
        let font = l.title(27.0);
        let mut s = shown.as_str();
        while self.c.width(self.f, font, s) > room - 12.0 {
            let mut rest = s.chars();
            rest.next();
            s = rest.as_str();
        }
        self.text(font, M, y + 20.0, Align::Left, INK, s);
        let end = M + self.c.width(self.f, font, s) + 3.0;
        self.c.rect(end, y - 6.0, 2.0, 32.0, INK);
        self.c.hline(M, y + 34.0, w - M * 2.0, 1.5, INK);

        let signs = t.keys == Keys::Signs;
        let rows = match t.keys {
            Keys::Small => ["1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm"],
            Keys::Big => ["1234567890", "QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"],
            Keys::Signs => ["!@#$%^&*()", "-_=+[]{}\\|", ";:'\",<>?~", "`£€§°¿¡"],
        };
        let unit = (w - 16.0) / 10.0;
        for (i, row) in rows.iter().enumerate() {
            let y = top + i as f32 * key;
            let mut x = (w - row.chars().count() as f32 * unit) / 2.0;
            if i == 3 {
                let (label, tap) = if signs { ("abc", Tap::Symbols) } else { ("Shift", Tap::Shift) };
                self.cap([8.0, y, x - 8.0, key], label, tap, t.keys == Keys::Big);
            }
            for ch in row.chars() {
                self.cap([x, y, unit, key], &ch.to_string(), Tap::Key(ch), false);
                x += unit;
            }
            if i == 3 {
                self.cap([x, y, w - 8.0 - x, key], "Delete", Tap::Rub, false);
            }
        }
        let mut x = 8.0;
        for (wide, label, tap) in [
            (1.5, if signs { "abc" } else { "#+=" }, Tap::Symbols),
            (1.0, "-", Tap::Key('-')),
            (1.0, "'", Tap::Key('\'')),
            (3.0, "Space", Tap::Key(' ')),
            (1.0, ".", Tap::Key('.')),
            (2.5, t.done, Tap::Done),
        ] {
            self.cap([x, top + 4.0 * key, wide * unit, key], label, tap, tap == Tap::Done);
            x += wide * unit;
        }
    }

    fn cap(&mut self, r: [f32; 4], label: &str, tap: Tap, strong: bool) {
        let [x, y, w, h] = r;
        let radius = match self.look {
            Look::Marble => 2.0,
            Look::Quiet => 8.0,
            Look::Nouveau => 16.0,
        };
        if strong {
            self.c.round(x + 3.0, y + 3.0, w - 6.0, h - 6.0, radius, INK);
        } else {
            self.c.round_line(x + 3.0, y + 3.0, w - 6.0, h - 6.0, radius, 1.0, FAINT);
        }
        let size = if label.chars().count() > 1 { 18.0 } else { 25.0 };
        let g = if strong { PAPER } else { INK };
        self.text(ty(Font::Jost, size), x + w / 2.0, y + h / 2.0 + size * 0.34, Align::Center, g, label);
        self.hits.push((r, tap));
    }

    /// A line or two over the page, out of the way of what's being done there.
    pub fn notice(&mut self, s: &str, place: Place) {
        let l = self.look;
        let w = self.c.w;
        let lines = self.c.wrap(self.f, l.body(20.0), s, w - 130.0, 4);
        let tall = lines.len() as f32 * 27.0 + 30.0;
        let y = match place {
            Place::AboveTabs => self.c.h - TAB_BAR - 20.0 - tall,
            Place::AboveKeyboard => 170.0,
            Place::Bottom => self.c.h - 20.0 - tall,
        };
        let r = if l == Look::Marble { 0.0 } else { 12.0 };
        self.c.round(M - 6.0, y - 6.0, w - M * 2.0 + 12.0, tall + 12.0, r, PAPER);
        self.c.round(M, y, w - M * 2.0, tall, r, INK);
        for (i, line) in lines.iter().enumerate() {
            self.text(l.body(20.0), w / 2.0, y + 35.0 + i as f32 * 27.0, Align::Center, PAPER, line);
        }
        self.hits.push(([0.0, y - 6.0, w, tall + 12.0], Tap::Dismiss));
    }
}
