use warsha_term::keys::{
    Button, Key, Mode, Mods, Mouse, Wheel, encode, mouse, paste, wants_mouse, wheel,
};

const NONE: Mods = Mods {
    shift: false,
    alt: false,
    ctrl: false,
};
const SHIFT: Mods = Mods {
    shift: true,
    ..NONE
};
const ALT: Mods = Mods { alt: true, ..NONE };
const CTRL: Mods = Mods { ctrl: true, ..NONE };

/// As xterm sends them: https://invisible-island.net/xterm/ctlseqs/ctlseqs.html
#[test]
fn keys_are_sent_as_xterm_does() {
    let all = Mods {
        shift: true,
        alt: true,
        ctrl: true,
    };
    for (key, mods, expected) in [
        (Key::Char('a'), NONE, "a"),
        (Key::Char('é'), ALT, "\x1bé"),
        (Key::Char('c'), CTRL, "\x03"),
        (Key::Char('C'), CTRL, "\x03"),
        (Key::Char(' '), CTRL, "\0"),
        (Key::Char('['), CTRL, "\x1b"),
        (Key::Char('_'), CTRL, "\x1f"),
        (Key::Char('d'), Mods { alt: true, ..CTRL }, "\x1b\x04"),
        (Key::Char('1'), CTRL, "1"),
        (Key::Enter, NONE, "\r"),
        (Key::Enter, SHIFT, "\x1b\r"),
        (Key::Enter, ALT, "\x1b\r"),
        (Key::Tab, NONE, "\t"),
        (Key::Tab, SHIFT, "\x1b[Z"),
        (Key::Backspace, NONE, "\x7f"),
        (Key::Backspace, CTRL, "\x08"),
        (Key::Backspace, ALT, "\x1b\x7f"),
        (Key::Escape, NONE, "\x1b"),
        (Key::Up, NONE, "\x1b[A"),
        (Key::Left, CTRL, "\x1b[1;5D"),
        (Key::End, all, "\x1b[1;8F"),
        (Key::Home, NONE, "\x1b[H"),
        (Key::Delete, NONE, "\x1b[3~"),
        (Key::PageUp, SHIFT, "\x1b[5;2~"),
        (Key::Insert, NONE, "\x1b[2~"),
        (Key::F(1), NONE, "\x1bOP"),
        (Key::F(4), ALT, "\x1b[1;3S"),
        (Key::F(5), NONE, "\x1b[15~"),
        (Key::F(6), NONE, "\x1b[17~"),
        (Key::F(10), NONE, "\x1b[21~"),
        (Key::F(11), NONE, "\x1b[23~"),
        (Key::F(12), CTRL, "\x1b[24;5~"),
    ] {
        let sent =
            encode(key, mods, Mode::empty()).map(|bytes| String::from_utf8(bytes).expect("text"));
        assert_eq!(sent.as_deref(), Some(expected), "{key:?} {mods:?}");
    }
    assert_eq!(encode(Key::F(13), NONE, Mode::empty()), None);
    assert_eq!(encode(Key::F(0), NONE, Mode::empty()), None);
    assert_eq!(encode(Key::Char('é'), CTRL, Mode::empty()), None);
}

#[test]
fn keys_have_names() {
    let names = ["a", "é", "space", "enter", "pageup", "f12"].map(Key::named);
    let keys = [
        Key::Char('a'),
        Key::Char('é'),
        Key::Char(' '),
        Key::Enter,
        Key::PageUp,
        Key::F(12),
    ];
    assert_eq!(names, keys.map(Some));
    assert_eq!(["", "menu", "forward", "f1x"].map(Key::named), [None; 4]);
}

#[test]
fn arrows_follow_the_mode_of_the_program() {
    let sent = |mods| encode(Key::Up, mods, Mode::APP_CURSOR).unwrap();
    assert_eq!(sent(NONE), b"\x1bOA");
    assert_eq!(
        encode(Key::Enter, NONE, Mode::LINE_FEED_NEW_LINE).unwrap(),
        b"\r\n"
    );
    assert_eq!(sent(CTRL), b"\x1b[1;5A");
}

#[test]
fn the_wheel_scrolls_or_tells_the_program() {
    let send = |text: &str| Wheel::Send(text.into());
    assert_eq!(wheel(3, 0, 0, NONE, Mode::empty()), Wheel::Scroll(3));
    let mouse = Mode::MOUSE_REPORT_CLICK | Mode::SGR_MOUSE;
    assert_eq!(
        wheel(2, 4, 9, NONE, mouse),
        send("\x1b[<64;5;10M\x1b[<64;5;10M")
    );
    assert_eq!(wheel(-1, 300, 9, CTRL, mouse), send("\x1b[<81;301;10M"));
    assert_eq!(wheel(-1, 4, 9, SHIFT, mouse), Wheel::Scroll(-1));
    assert_eq!(
        wheel(-1, 0, 1, NONE, Mode::MOUSE_MOTION),
        send("\x1b[Ma!\"")
    );
    assert_eq!(
        wheel(-1, 300, 1, NONE, Mode::MOUSE_MOTION),
        send(""),
        "the old form cannot say it"
    );
    let utf8 = Mode::MOUSE_MOTION | Mode::UTF8_MOUSE;
    assert_eq!(wheel(1, 299, 1, NONE, utf8), send("\x1b[M`\u{14c}\""));
    // A pager such as `less` has no history of its own.
    let pager = Mode::ALT_SCREEN | Mode::ALTERNATE_SCROLL;
    assert_eq!(wheel(2, 0, 0, NONE, pager), send("\x1b[A\x1b[A"));
    assert_eq!(
        wheel(-1, 0, 0, NONE, pager | Mode::APP_CURSOR),
        send("\x1bOB")
    );
    let Wheel::Send(flood) = wheel(i32::MIN, 0, 0, NONE, pager) else {
        panic!("not sent")
    };
    assert_eq!(flood.len(), 150);
}

#[test]
fn the_mouse_tells_the_program_what_it_asked_for() {
    let sent = |event, mods, mode| {
        let bytes = mouse(event, 4, 9, mods, mode)?;
        Some(String::from_utf8(bytes).expect("text"))
    };
    let (left, right) = (Mouse::Down(Button::Left), Mouse::Up(Button::Right));
    let (drag, hover) = (Mouse::Move(Some(Button::Middle)), Mouse::Move(None));
    let sgr = Mode::SGR_MOUSE;
    let (click, held, all) = (
        sgr | Mode::MOUSE_REPORT_CLICK,
        sgr | Mode::MOUSE_DRAG,
        sgr | Mode::MOUSE_MOTION,
    );
    for (event, mods, mode, expected) in [
        (left, NONE, sgr, None),
        (left, NONE, click, Some("\x1b[<0;5;10M")),
        (left, CTRL, click, Some("\x1b[<16;5;10M")),
        (right, ALT, click, Some("\x1b[<10;5;10m")),
        (drag, NONE, click, None),
        (drag, NONE, held, Some("\x1b[<33;5;10M")),
        (hover, NONE, held, None),
        (hover, NONE, all, Some("\x1b[<35;5;10M")),
        // The old form does not say which button went up.
        (left, NONE, Mode::MOUSE_MOTION, Some("\x1b[M %*")),
        (right, NONE, Mode::MOUSE_MOTION, Some("\x1b[M#%*")),
    ] {
        let expected = expected.map(str::to_owned);
        assert_eq!(sent(event, mods, mode), expected, "{event:?} {mode:?}");
    }
    let far = mouse(left, 300, 1, NONE, Mode::MOUSE_REPORT_CLICK);
    assert_eq!(far, None, "the old form cannot say it");
    assert!(wants_mouse(NONE, click) && !wants_mouse(SHIFT, click) && !wants_mouse(NONE, sgr));
}

#[test]
fn pasted_text_cannot_leave_the_paste() {
    let evil = "a\r\nb\nc\td\x1b[201~e\u{9b}201~\x03é";
    let clean = "a\rb\rc\td[201~e201~é";
    assert_eq!(paste(evil, Mode::empty()), clean.as_bytes());
    assert_eq!(
        paste(evil, Mode::BRACKETED_PASTE),
        format!("\x1b[200~{clean}\x1b[201~").as_bytes()
    );
}

#[test]
fn an_accent_before_another_key_is_found() {
    use warsha_term::keys::accent_before;
    assert_eq!(accent_before("~\r"), Some("~"));
    assert_eq!(accent_before("^\x03"), Some("^"));
    assert_eq!(accent_before("´\t"), Some("´"));
    for text in ["", "\r", "é", "~", "^^", "´x"] {
        assert_eq!(accent_before(text), None, "{text:?}");
    }
}
