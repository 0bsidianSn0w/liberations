//! Pictures of every page, with made-up books, to check how they look without a Kindle.

use super::{look::PAPER, *};
use liberations::library;
use std::path::Path;

/// Draws the pages in each look, at a size such as 600 by 744.
pub fn mockups(folder: &Path, size: (u32, u32)) -> std::result::Result<(), String> {
    let home = tempfile::tempdir().map_err(|e| e.to_string())?;
    let shelf = Shelf { home: home.path().into(), folder: home.path().into() };
    let mut app = App::new(shelf, size, channel().0);
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let shoot = |app: &mut App, name: &str| {
        for look in Look::ALL {
            app.look = look;
            app.draw();
            let file = folder.join(format!("{}-{name}.png", look.key()));
            app.c.map.save_png(&file).map_err(|e| e.to_string())?;
        }
        Ok::<_, String>(())
    };

    shoot(&mut app, "welcome")?;
    app.cards = vec![(1, "Borchester Libraries".into())];
    shoot(&mut app, "empty")?;
    let books = [
        ("The Wind in the Willows", "Kenneth Grahame", 2, false),
        ("Three Men in a Boat (To Say Nothing of the Dog)", "Jerome K. Jerome", 9, false),
        ("Middlemarch", "George Eliot", 21, false),
        ("Cranford", "Elizabeth Gaskell", 0, true),
    ];
    for (i, (title, author, days, hold)) in books.into_iter().enumerate() {
        let book = Book {
            id: i.to_string(),
            title: title.into(),
            author: author.into(),
            series: None,
            cover: None,
            available: i % 2 == 0,
            expected: Some(now() + 30 * DAY),
            readable: true,
        };
        app.search.found.extend([(1, book.clone()), (1, book.clone())]);
        let loan =
            library::Loan { id: i.to_string(), book, until: Some(now() + days * DAY), renewals: 1, hold };
        app.loans.push((1, Item { loan, file: None }));
    }
    shoot(&mut app, "books")?;
    app.tap(Tap::Loan(1));
    shoot(&mut app, "loan")?;
    app.tap(Tap::Return);
    shoot(&mut app, "return")?;
    app.stack.clear();
    app.tab = 1;
    app.search.words = "boats".into();
    shoot(&mut app, "found")?;
    app.tap(Tap::Found(2));
    shoot(&mut app, "book")?;
    app.say("You've reached your library's limit. Return a book or cancel a hold first.");
    shoot(&mut app, "notice")?;
    app.notice = None;
    app.tap(Tap::Search);
    shoot(&mut app, "search")?;
    app.type_in(Field::Library, "borchester".into());
    shoot(&mut app, "library")?;
    app.library_name = "Borchester Libraries".into();
    app.type_in(Field::Number, String::new());
    shoot(&mut app, "number")?;
    app.type_in(Field::Pin, "1234".into());
    shoot(&mut app, "pin")?;
    app.stack.clear();
    app.tab = 2;
    shoot(&mut app, "settings")
}

/// The picture in the Kindle's library, shaped like the cover of a book.
pub fn icon(file: &Path) -> std::result::Result<(), String> {
    let fonts = Fonts::load();
    let (w, h) = (600.0, 860.0);
    let mut c = Canvas::new(w as u32, h as u32, 167.0);
    c.clear(PAPER);
    look::outline(&mut c, 16.0, 16.0, w - 32.0, h - 32.0, 5.0, look::INK);
    c.text(&fonts, ty(Font::Jost, 88.0).bold(), w / 2.0, 190.0, Align::Center, look::INK, "Liberations");
    // Books on a shelf, with one leaning on the rest.
    let shelf = 660.0;
    let mut x = 110.0;
    for (wide, tall, g) in [(62.0, 330.0, look::INK), (46.0, 280.0, look::FAINT), (74.0, 360.0, look::INK)] {
        c.round(x, shelf - tall, wide, tall, 6.0, g);
        c.rect(x + 10.0, shelf - tall + 40.0, wide - 20.0, 5.0, PAPER);
        c.rect(x + 10.0, shelf - 60.0, wide - 20.0, 5.0, PAPER);
        x += wide + 8.0;
    }
    let leaning = c.path(|p| {
        p.move_to(x + 100.0, shelf);
        p.line_to(x + 6.0, shelf - 290.0);
        p.line_to(x + 62.0, shelf - 308.0);
        p.line_to(x + 156.0, shelf - 18.0);
        p.close();
    });
    if let Some(p) = leaning {
        c.fill(&p, look::INK);
    }
    c.rect(80.0, shelf + 2.0, w - 160.0, 8.0, look::INK);
    c.text(&fonts, ty(Font::Jost, 42.0), w / 2.0, 765.0, Align::Center, look::SOFT, "library books");
    let grey = image::GrayImage::from_raw(w as u32, h as u32, c.grey()).expect("the canvas's own size");
    image::imageops::resize(&grey, 330, 473, image::imageops::FilterType::Triangle)
        .save(file)
        .map_err(|e| e.to_string())
}
