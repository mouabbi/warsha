use proptest::prelude::*;
use warsha_term::engine::{Engine, Size};
use warsha_term::frame::Palette;
use warsha_term::links::{Link, Target};
use warsha_term::select::Selected;

fn engine(cols: u16, rows: u16, output: &str) -> Engine {
    let palette = Palette {
        foreground: 0xffffff,
        background: 0,
        cursor: 0xffffff,
        ansi: [0; 16],
        keep_readable: false,
    };
    let size = Size {
        cols,
        rows,
        cell_width: 8,
        cell_height: 16,
    };
    let mut engine = Engine::new(size, 2000, palette);
    engine.feed(output.as_bytes());
    engine
}

/// What is under the `^` of the second line.
fn under(text: &str, mark: &str) -> Vec<Target> {
    let engine = engine(120, 3, text);
    let links = engine.links_at(mark.find('^').expect("a mark") as u16, 0);
    links.into_iter().map(|link| link.target).collect()
}

fn web(address: &str) -> Vec<Target> {
    vec![Target::Web(address.into())]
}

fn file(name: &str) -> Vec<Target> {
    vec![Target::File(name.into())]
}

#[test]
fn web_addresses_end_before_the_sentence() {
    let link = |text: &str| under(text, "     ^");
    assert_eq!(link("See https://a.b/c?d=e#f."), web("https://a.b/c?d=e#f"));
    assert_eq!(link("See (http://a.b/c)."), web("http://a.b/c"));
    assert_eq!(link("See https://a.b/c_(d)."), web("https://a.b/c_(d)"));
    assert_eq!(link("See \"HTTPS://a.b\""), web("HTTPS://a.b"));
    assert_eq!(link("See https://a.b/漢字。"), web("https://a.b/漢字"));
    assert_eq!(link("See https://"), []);
    assert_eq!(link("See ftp://a.b/c"), []);
    assert_eq!(link("See https://good.com@bad.com/"), []);
    assert_eq!(link("See https:///good.com@bad.com/"), []);
    assert_eq!(link("See (https://a.b/c[d])])."), web("https://a.b/c[d]"));
    assert_eq!(link("See https://a.b/@me"), web("https://a.b/@me"));
    // One inside another belongs to it.
    let text = "https://a.b/https://c.d https://e.f";
    assert_eq!(
        under(text, "               ^"),
        web("https://a.b/https://c.d")
    );
    assert_eq!(
        under(text, "                          ^"),
        web("https://e.f")
    );
    assert_eq!(under(text, "                       ^"), []);
}

#[test]
fn a_link_over_several_rows_is_one() {
    let engine = engine(10, 4, "at https://example.com/x ok");
    let expected = Link {
        target: Target::Web("https://example.com/x".into()),
        cells: [(0, 3, 7), (1, 0, 10), (2, 0, 4)]
            .map(|(row, col, cells)| Selected { row, col, cells })
            .into(),
    };
    for (col, row) in [(3, 0), (9, 0), (0, 1), (3, 2)] {
        assert_eq!(
            engine.links_at(col, row),
            std::slice::from_ref(&expected),
            "{col} {row}"
        );
    }
    assert_eq!(engine.links_at(4, 2), []);
    assert_eq!(engine.links_at(10, 0), []);
    assert_eq!(engine.links_at(0, 4), []);
}

#[test]
fn an_address_is_never_cut() {
    let long = format!("https://a.b/{}", "x".repeat(1900));
    assert_eq!(engine(40, 60, &long).links_at(0, 0).len(), 1);
    // Here it goes on further than it is read.
    assert_eq!(engine(10, 200, &long).links_at(0, 0), []);
    assert_eq!(engine(10, 200, &long).links_at(0, 190), []);
    let long = format!("https://a.b/{}.{}", "x".repeat(997), "x".repeat(900));
    assert_eq!(
        engine(10, 200, &long).links_at(0, 0),
        [],
        "a dot at the end of what is read"
    );
}

#[test]
fn files_come_without_their_line() {
    let link = |text: &str| under(text, "     ^");
    assert_eq!(link("  --> src/main.rs:12:5"), []);
    assert_eq!(link("at   src/main.rs:12:5"), file("src/main.rs"));
    assert_eq!(link(r"at C:\a\b.rs:12: error"), file(r"C:\a\b.rs"));
    assert_eq!(link("a.ts(12,5): error"), []);
    assert_eq!(link("(src/a.ts(12,5): error"), file("src/a.ts"));
    assert_eq!(link("see notes.txt."), file("notes.txt"));
    assert_eq!(link("one two three"), []);
    assert_eq!(link("1.2.3.4:80"), []);
    let quoted = vec![
        Target::File(r"C:\My Folder\x.py".into()),
        Target::File(r"C:\My".into()),
    ];
    assert_eq!(link(r#"in "C:\My Folder\x.py", line 3"#), quoted);
}

#[test]
fn a_program_can_name_the_target_of_a_text() {
    let link = |address: &str| {
        let text = format!("\x1b]8;;{address}\x1b\\here\x1b]8;;\x1b\\ not");
        let engine = engine(40, 2, &text);
        assert_eq!(engine.links_at(5, 0), []);
        let links = engine.links_at(1, 0);
        assert!(links.iter().all(|link| link.cells[0].cells == 4));
        links
            .into_iter()
            .map(|link| link.target)
            .collect::<Vec<_>>()
    };
    assert_eq!(link("https://a.b/c"), web("https://a.b/c"));
    assert_eq!(link("file:///C:/a%20b/c.txt"), file("C:/a b/c.txt"));
    for address in [
        "file://server/share/x",
        "file:////server/share/x",
        "file:///etc/passwd",
        "ms-settings:privacy",
        "javascript:alert(1)",
        "C:\\Windows\\System32\\calc.exe",
        "https://",
        "https://a b",
        "https://good.com@bad.com",
        "https:///good.com@bad.com",
        "https://a.b/\u{202e}moc",
    ] {
        assert_eq!(link(address), [], "{address}");
    }
}

proptest! {
    #[test]
    fn no_output_can_break_it(
        text in "(\\PC|:|\"|https://|a\\.b|/|:1|漢|\r\n|\t|\x1b\\[[0-9]?[ABCDHJKLMPSTX@]|\x1b\\]8;;http://x\x07|\x1b\\]8;;\x07){0,60}",
        scroll in 0..9,
    ) {
        let mut engine = engine(12, 4, &text);
        engine.scroll(scroll);
        for row in 0..4 {
            for col in 0..12 {
                for link in engine.links_at(col, row) {
                    let has = |c: &Selected| c.row == row && (c.col..c.col + c.cells).contains(&col);
                    prop_assert!(link.cells.iter().any(has), "{link:?} {col} {row}");
                }
            }
        }
    }
}
