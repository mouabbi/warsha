use std::process::Command;

use proptest::prelude::*;
use warsha_core::paths::{Shell, clean_name, paste_text, quote, wsl_path};

const SHELLS: [Shell; 3] = [Shell::PowerShell, Shell::Cmd, Shell::Posix];

/// Names that Windows allows and that a careless quote would break.
#[cfg(windows)]
const NAMES: [&str; 10] = [
    "two words.png",
    "it's.png",
    "‘curly’ ‚quotes‛.png",
    "été.png",
    "صورة ١.png",
    "👩‍💻 🎉.png",
    "a&b;c,d^e!f.png",
    "$HOME `x` $(x).png",
    "100% sure.png",
    "[1] {2} (3) #4 @5 =6 ~7.png",
];

#[test]
fn paths_are_quoted_for_each_shell() {
    let all = |path| SHELLS.map(|shell| quote(path, shell));
    let some = |text: &str| Some(text.to_owned());
    assert_eq!(
        all("C:/a_b-1.png"),
        [
            some("C:/a_b-1.png"),
            some("C:/a_b-1.png"),
            some("C:/a_b-1.png")
        ]
    );
    assert_eq!(
        all(r"C:\a.png"),
        [some(r"C:\a.png"), some(r"C:\a.png"), some(r"'C:'\\'a.png'")]
    );
    assert_eq!(all("a b"), [some("'a b'"), some("\"a b\""), some("'a b'")]);
    assert_eq!(
        all("it's"),
        [some("'it''s'"), some("\"it's\""), some(r"'it'\''s'")]
    );
    assert_eq!(all("a’b"), [some("'a’’b'"), some("\"a’b\""), some("'a’b'")]);
    assert_eq!(all("a\"b"), [some("'a\"b'"), None, some("'a\"b'")]);
    assert_eq!(all("%PATH%"), [some("'%PATH%'"), None, some("'%PATH%'")]);
    assert_eq!(quote("!PATH!", Shell::Cmd), None);
    assert_eq!(quote(r"C:\a b\", Shell::Cmd), some(r#""C:\a b\\""#));
    // In fish, \' between quotes does not end them.
    assert_eq!(
        quote(r"a\'; echo #", Shell::Posix),
        some(r"'a'\\''\''; echo #'")
    );
    assert_eq!(all("50%"), [some("'50%'"), some("\"50%\""), some("'50%'")]);
}

#[test]
fn nothing_can_press_enter_or_end_the_paste() {
    for path in [
        "a\nb",
        "a\rb",
        "a\u{1b}[201~b",
        "a\tb",
        "a\u{9b}201~b",
        "a\0b",
        "\n",
        "",
    ] {
        for shell in SHELLS {
            assert_eq!(quote(path, shell), None, "{path:?}");
        }
    }
    assert_eq!(paste_text(&["a b", "c", "d\ne"], Shell::Posix), Err("d\ne"));
    assert_eq!(
        paste_text(&["a b", "c"], Shell::Posix),
        Ok("'a b' c".into())
    );
}

#[test]
fn wsl_finds_files_of_windows() {
    let path = |path| wsl_path(path, "Ubuntu");
    let some = |text: &str| Some(text.to_owned());
    assert_eq!(path(r"C:\Users\A B\é.png"), some("/mnt/c/Users/A B/é.png"));
    assert_eq!(path("d:/x"), some("/mnt/d/x"));
    assert_eq!(path(r"\\?\C:\x"), some("/mnt/c/x"));
    assert_eq!(
        path(r"\\wsl.localhost\ubuntu\home\me\a"),
        some("/home/me/a")
    );
    assert_eq!(path(r"\\WSL$\Ubuntu\a"), some("/a"));
    assert_eq!(path(r"\\wsl$\Ubuntu"), some("/"));
    assert_eq!(path(r"\\?\UNC\wsl.localhost\Ubuntu\a"), some("/a"));
    for other in [
        r"\\wsl.localhost\Debian\a",
        r"\\server\share\a",
        "relative",
        "C:x",
        r"\a",
        r"1:\a",
        "",
    ] {
        assert_eq!(path(other), None, "{other}");
    }
}

#[test]
fn names_work_on_windows_and_linux() {
    for name in [
        "a.png",
        "two words.tar.gz",
        "été.png",
        "صورة ١.png",
        "👩‍💻.png",
        ".env",
        "it's 50%",
        "console.log",
        "COM.txt",
        "com10",
    ] {
        assert_eq!(clean_name(name), name);
    }
    for (name, clean) in [
        ("../../etc/passwd", "....etcpasswd"),
        (r"C:\a\b.png", "Cab.png"),
        ("a\n\u{1b}[2J.png", "a[2J.png"),
        ("a<b>c|d?e*f\"g.png", "abcdefg.png"),
        ("report\u{202e}gnp.exe", "reportgnp.exe"),
        ("a. . .", "a"),
        ("  a", "a"),
        ("con", "file"),
        ("NUL .txt", "file.txt"),
        ("CON:.png", "file.png"),
        ("com1.tar.gz", "file.tar.gz"),
        ("LPT².png", "file.png"),
        ("conin$", "file"),
        ("", "file"),
        ("..", "file"),
        ("/", "file"),
    ] {
        assert_eq!(clean_name(name), clean, "{name:?}");
    }
    let long = clean_name(&format!("{}.png", "é".repeat(300)));
    assert_eq!((long.len(), long.ends_with("é.png")), (200, true));
    assert_eq!(clean_name(&"a".repeat(300)).len(), 200);
    assert_eq!(clean_name(&format!("a.{}", "b".repeat(300))).len(), 200);
    // Shortening makes no device and no other extension.
    let spaces = " ".repeat(250);
    assert_eq!(
        clean_name("my holiday photo 2.png"),
        "my holiday photo 2.png"
    );
    assert_eq!(clean_name(&format!("a b{spaces}c d")), "a b c d");
    assert_eq!(clean_name(&format!("CON{spaces}x")), "CON x");
    assert_eq!(
        clean_name(&format!("photo.png{spaces}.exe")),
        "photo.png .exe"
    );
    let program = format!("{}.exe.{}", "a".repeat(196), "x".repeat(30));
    assert_eq!(clean_name(&program), format!("{}_exe", "a".repeat(196)));
    let marks = "\u{301}".repeat(200);
    assert!(clean_name(&format!("CON {marks}.png")).starts_with("CON \u{301}"));
}

#[cfg(unix)]
fn read_by_sh(quoted: &str) -> Vec<u8> {
    let script = format!("printf '%s\\0' {quoted}");
    Command::new("sh")
        .args(["-c", &script])
        .output()
        .expect("sh runs")
        .stdout
}

#[cfg(unix)]
#[test]
fn a_real_sh_reads_the_same_paths() {
    let paths = [
        "it's a \"test\"",
        "$HOME `x` $(x) !!",
        "صورة 👩‍💻",
        "a\\b\\",
        "*",
        "plain",
        "-n",
    ];
    let expected: String = paths.iter().map(|path| format!("{path}\0")).collect();
    assert_eq!(
        read_by_sh(&paste_text(&paths, Shell::Posix).unwrap()),
        expected.as_bytes()
    );
}

/// Every shell opens files with difficult names through the pasted text.
#[cfg(windows)]
#[test]
fn real_shells_of_windows_open_the_files() {
    use base64::Engine;
    use std::os::windows::process::CommandExt;

    let folder = std::env::temp_dir().join(format!("warsha paths {}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for (n, name) in NAMES.iter().enumerate() {
        let path = folder.join(name);
        let content = format!("content {n}");
        std::fs::write(&path, &content).unwrap();
        let path = path.to_str().unwrap();

        let command = format!("type {}", quote(path, Shell::Cmd).expect("a path for cmd"));
        let output = Command::new("cmd")
            .raw_arg(format!("/d /s /c \"{command}\""))
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            content,
            "cmd: {name}"
        );

        let quoted = quote(path, Shell::PowerShell).expect("a path for PowerShell");
        let script = format!("[Console]::Out.Write((Get-Content -Raw -LiteralPath {quoted}))");
        let script: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let script = base64::engine::general_purpose::STANDARD.encode(script);
        let output = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &script])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            content,
            "PowerShell: {name}"
        );
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

proptest! {
    #[test]
    fn cleaned_names_are_always_usable(name in "(\\PC|[a-z. /\\\\:\u{0}-\u{1f}]|CON|\\.){0,300}") {
        let clean = clean_name(&name);
        prop_assert!(!clean.is_empty() && clean.len() <= 200);
        prop_assert!(!clean.contains(|c: char| c.is_control() || "/\\:".contains(c)));
        prop_assert!(!clean.ends_with(['.', ' ']) && clean != "CON");
        prop_assert_eq!(clean_name(&clean), clean.clone(), "cleaning twice changes nothing");
        prop_assert!(!clean.contains("  "));
        let long = clean_name(&format!("{name}{}", ".x".repeat(150)));
        prop_assert_eq!(clean_name(&long), long.clone());
    }
}

#[cfg(unix)]
proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn sh_reads_any_path_as_one_word(path in "(\\PC|['\"\\\\$`!*~ ]){1,30}") {
        if let Some(quoted) = quote(&path, Shell::Posix) {
            prop_assert_eq!(read_by_sh(&quoted), [path.as_bytes(), b"\0"].concat());
        }
    }
}

#[test]
fn a_reported_folder_needs_a_drive() {
    use warsha_core::paths::local_folder;
    let folder = |text| local_folder(text);
    assert_eq!(folder(r"C:\Users\me").as_deref(), Some(r"C:\Users\me"));
    assert_eq!(folder("/d:/a b").as_deref(), Some(r"d:\a b"));
    for text in [
        "",
        "/",
        "/home/me",
        r"\\server\share",
        r"\\?\C:\x",
        "//C:/x",
        "C:",
        "C:x",
        "C:\\a\nb",
    ] {
        assert_eq!(folder(text), None, "{text}");
    }
}

#[test]
fn files_in_the_output_are_only_looked_for_on_drives() {
    use warsha_core::paths::written_file;
    let file = |name| written_file(name, Some(r"C:\work\"));
    assert_eq!(file("src/main.rs").as_deref(), Some(r"C:\work\src\main.rs"));
    assert_eq!(file(r"..\a b.txt").as_deref(), Some(r"C:\work\..\a b.txt"));
    assert_eq!(file("/temp/x").as_deref(), Some(r"C:\temp\x"));
    assert_eq!(file("D:/x.txt").as_deref(), Some(r"D:\x.txt"));
    for name in [
        r"\\server\share\x",
        "//server/share",
        r"\\?\C:\x",
        r"/\server\x",
        "C:x",
        r"C:\x:stream",
        "x:stream",
        "a\nb",
    ] {
        assert_eq!(file(name), None, "{name}");
    }
    assert_eq!(written_file("main.rs", None), None);
    assert_eq!(written_file("main.rs", Some(r"\\server\share")), None);
}
