use std::fs;
use std::path::PathBuf;

use proptest::prelude::*;
use warsha_core::hosts::ssh_config::{Entry, load, parse};
use warsha_core::hosts::{Host, Invalid, Transport};

fn host(address: &str) -> Host {
    Host {
        name: "x".into(),
        address: address.into(),
        ..Host::default()
    }
}

fn some(text: &str) -> Option<String> {
    Some(text.into())
}

#[test]
fn usual_hosts_are_accepted() {
    for address in [
        "example.com",
        "10.0.0.5",
        "[fe80::1%en0]",
        "::1",
        "my_alias",
        "büro",
    ] {
        assert_eq!(host(address).checked(), Ok(host(address)), "{address}");
    }
    for user in ["me", "DOMAIN\\me", "me@corp.example", "first.last+x"] {
        assert!(
            Host {
                user: some(user),
                ..host("h")
            }
            .checked()
            .is_ok(),
            "{user}"
        );
    }
    for jump in [
        "bastion",
        "me@bastion:22",
        "a,me@b:22,[::1]:22",
        "me@corp@bastion",
        "me@[fe80::1]",
    ] {
        assert!(
            Host {
                jump_hosts: some(jump),
                ..host("h")
            }
            .checked()
            .is_ok(),
            "{jump}"
        );
    }
    for path in [
        "~/.ssh/id_ed25519",
        "~\\.ssh\\id",
        "C:\\Users\\A B\\.ssh\\id",
        "d:/id",
        "\\\\pc\\keys\\id",
    ] {
        assert!(
            Host {
                identity_file: some(path),
                ..host("h")
            }
            .checked()
            .is_ok(),
            "{path}"
        );
    }
    let folder = "~/it's a \"folder\"; $(x)";
    assert!(
        Host {
            folder: some(folder),
            port: Some(65535),
            ..host("h")
        }
        .checked()
        .is_ok()
    );
}

#[test]
fn values_that_ssh_could_read_as_options_are_refused() {
    let long = "a".repeat(254);
    for address in [
        "-oProxyCommand=calc",
        " -oProxyCommand=calc",
        "-l",
        "a b",
        "a\tb",
        "host;rm",
        "a@b",
        "a/b",
        "a,b",
        "a\"b",
        "a\\b",
        "$(x)",
        "`x`",
        "a|b",
        "a&b",
        "a\nb",
        "",
        " ",
        &long,
    ] {
        assert_eq!(
            host(address).checked(),
            Err(Invalid::Address),
            "{address:?}"
        );
    }
    for user in [
        "-l root", "-lroot", "a b", "a;b", "a\nb", "me\\", "a$b", "a%b", "a:b", &long,
    ] {
        assert_eq!(
            Host {
                user: some(user),
                ..host("h")
            }
            .checked(),
            Err(Invalid::User),
            "{user:?}"
        );
    }
    for jump in [
        "-oProxyCommand=x",
        "a,-oProxyCommand=x",
        "me@-oProxyCommand=x",
        "-l@b",
        "a,,b",
        "a,",
        "a, b",
        "@b",
        "me@",
        "b:99999",
        "b:0",
        "b:",
        "b:x",
        "::1",
        "[::1",
        "[::1]x",
        "[-x]",
        "a%h",
        "a$IFS-Fevil@b",
        "a%h@b",
    ] {
        let refused = Host {
            jump_hosts: some(jump),
            ..host("h")
        }
        .checked();
        assert_eq!(refused, Err(Invalid::JumpHosts), "{jump:?}");
    }
    let long = format!("~/{}", "a".repeat(1023));
    for path in [
        "relative\\key",
        "-i",
        "id",
        "C:id",
        "~",
        "~other/id",
        "~/a\nb",
        &long,
    ] {
        let refused = Host {
            identity_file: some(path),
            ..host("h")
        }
        .checked();
        assert_eq!(refused, Err(Invalid::IdentityFile), "{path:?}");
    }
    for folder in ["a\u{1b}[2Jb", "a\0b", &long] {
        assert_eq!(
            Host {
                folder: some(folder),
                ..host("h")
            }
            .checked(),
            Err(Invalid::Folder)
        );
    }
    assert_eq!(
        Host {
            port: Some(0),
            ..host("h")
        }
        .checked(),
        Err(Invalid::Port)
    );
}

#[test]
fn a_host_needs_a_name() {
    let named = |name: &str| {
        Host {
            name: name.into(),
            ..host("h")
        }
        .checked()
        .map(|host| host.name)
    };
    assert_eq!(named(" Büro 1 "), Ok("Büro 1".into()));
    assert_eq!(named(&"é".repeat(128)), Ok("é".repeat(128)));
    assert_eq!(named(" \n"), Err(Invalid::NoName));
    assert_eq!(named(&"é".repeat(129)), Err(Invalid::Name));
    assert_eq!(named("a\u{7}b"), Err(Invalid::Name));
    assert_eq!(named("a\u{202e}b"), Err(Invalid::Name));
}

#[test]
fn equal_hosts_are_stored_equally() {
    let entered = Host {
        name: " n ".into(),
        address: " h ".into(),
        user: some(""),
        identity_file: some("  "),
        jump_hosts: some(""),
        folder: some("~"),
        ..Host::default()
    };
    let clean = Host {
        name: "n".into(),
        address: "h".into(),
        ..Host::default()
    };
    assert_eq!(entered.checked(), Ok(clean));

    let device = Host {
        user: some("me"),
        folder: some("~/a"),
        transport: Transport::Tailscale,
        ..host("box.ts.net")
    };
    let entered = Host {
        port: Some(0),
        jump_hosts: some("-x"),
        identity_file: some("~/.ssh/id"),
        ..device.clone()
    };
    assert_eq!(
        entered.checked(),
        Ok(device),
        "Tailscale has no use for these"
    );
}

fn aliases(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.alias.as_str()).collect()
}

fn alone(text: &str) -> Vec<Entry> {
    parse(text, &mut |_| Vec::new())
}

/// The test of Govi, with two changes. It lists `quoted host` too, but such a host is refused
/// later. And it includes files for one host only, where `ssh.exe` sees no new hosts.
#[test]
fn hosts_of_the_configuration_are_found() {
    let text = "
        # comment
        Host *
          ServerAliveInterval 30
        Host web web-alias \"quoted host\"
          HostName 203.0.113.10
          User deploy
          Port 2222
          Port 9999
        Host=db
          hostname=db.internal  # trailing comment
        Host !bad prod-*
          User nobody
        Match host foo
          User matched
        Host -oProxyCommand=evil
          User evil
        Host *
        Include conf.d/*
        Include loop
        ";
    let mut loops = 0;
    let entries = parse(text, &mut |pattern| match pattern {
        "conf.d/*" => vec!["Host extra\n  User x\nHost web\n  User ignored\n".into()],
        "loop" => {
            loops += 1;
            vec![format!("Include loop\nHost deep{loops}")]
        }
        _ => panic!("{pattern}"),
    });
    assert_eq!(aliases(&entries)[..4], ["web", "web-alias", "db", "extra"]);
    let web = Entry {
        alias: "web".into(),
        host_name: some("203.0.113.10"),
        user: some("deploy"),
        port: Some(2222),
    };
    assert_eq!(entries[0], web);
    assert_eq!(
        entries[1],
        Entry {
            alias: "web-alias".into(),
            ..web
        }
    );
    assert_eq!(
        (entries[2].host_name.as_deref(), &entries[2].user),
        (Some("db.internal"), &None)
    );
    assert_eq!(entries[3].user.as_deref(), Some("x"));
    assert_eq!(loops, 16, "the same depth as OpenSSH");
    assert_eq!(entries.len(), 4 + 16);
    assert!(entries[4..].iter().all(|entry| entry.user.is_none()));
}

#[test]
fn lines_are_split_as_openssh_does() {
    let user = |line: &str| alone(&format!("Host h\n{line}")).remove(0).user;
    for (line, expected) in [
        ("User me", some("me")),
        ("\tUSER \t me  other", some("me")),
        ("User = me", some("me")),
        ("User= me", some("me")),
        ("User \"a b\"", some("a b")),
        ("User 'a \"b'", some("a \"b")),
        ("User a\\ b", some("a b")),
        ("User CORP\\me", some("CORP\\me")),
        ("User \"a\\\"b\"", some("a\"b")),
        ("User \"\"", some("")),
        ("User a#b", some("a#b")),
        ("User #b", None),
        ("User", None),
        ("#User me", None),
        ("Username me", None),
    ] {
        assert_eq!(user(line), expected, "{line}");
    }
    let ports = |line: &str| alone(&format!("Host h\n{line}")).remove(0).port;
    assert_eq!(ports("Port 0\nPort 70000\nPort x\nPort 22"), Some(22));
    assert_eq!(
        aliases(&alone("\u{feff}Host = a\r\nHost b\rHost c")),
        ["a", "b", "c"]
    );
}

/// All as `ssh -G` of OpenSSH 9.6 answers.
#[test]
fn values_are_those_that_ssh_uses() {
    let read = |text: &str, file: &str| -> Vec<(String, Option<String>, Option<u16>)> {
        let entries = parse(text, &mut |_| vec![file.into()]);
        entries
            .into_iter()
            .map(|entry| (entry.alias, entry.user, entry.port))
            .collect()
    };
    let is =
        |alias: &str, user: Option<&str>, port| (alias.to_owned(), user.map(str::to_owned), port);

    let first = read("Port 5\nHost *\nUser all\nHost web\nUser me\nPort 6", "");
    assert_eq!(
        first,
        [is("web", Some("all"), Some(5))],
        "the first value counts, not the closest"
    );
    let last = read("Host a\nUser me\nHost b\nMatch all\nUser all\nPort 2", "");
    assert_eq!(
        last,
        [is("a", Some("me"), Some(2)), is("b", Some("all"), Some(2))]
    );
    let condition = read("Host a\nMatch user x\nUser me\nMatch host a\nPort 5", "");
    assert_eq!(
        condition,
        [is("a", None, None)],
        "conditions are not checked"
    );

    let common = read(
        "Host a\nInclude x\nPort 5\nHost b\nInclude x",
        "User me\nHost b c\nPort 6\nHost *\nPort 7",
    );
    assert_eq!(
        common,
        [is("a", Some("me"), Some(7)), is("b", Some("me"), Some(6))],
        "`c` is not for `ssh c`"
    );
    let everywhere = read("Host a\nHost *\nInclude x", "Host c\nUser me");
    assert_eq!(everywhere, [is("a", None, None), is("c", Some("me"), None)]);
}

#[test]
fn a_strange_file_costs_little() {
    let start = std::time::Instant::now();
    let many: String = (0..40_000).map(|n| format!("Host h{n}\n")).collect();
    assert_eq!(alone(&many).len(), 1000);
    let same = format!(
        "Host {}\n{}",
        "a ".repeat(100_000),
        "User x\n".repeat(50_000)
    );
    assert_eq!(alone(&same).len(), 1);
    let names: String = (0..2000).map(|n| format!("h{n} ")).collect();
    assert_eq!(
        alone(&format!("Host {names}\nUser {}", "x".repeat(20_000)))[0].user,
        None
    );
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}

/// A home folder that is removed after the test.
struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("warsha-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join(".ssh/conf.d")).expect("a folder");
        Self(path)
    }

    fn write(&self, name: &str, text: &str) {
        fs::write(self.0.join(name), text).expect("a file");
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn included_files_are_found() {
    // The folder's own name is no pattern.
    let home = Home::new("hosts-[a]");
    assert_eq!(load(&home.0).unwrap(), []);
    home.write(".ssh/conf.d/2", "Host two");
    home.write(".ssh/conf.d/1", "Host one");
    home.write(".ssh/conf.d/.hidden", "Host hidden");
    home.write("more", "Host more");
    fs::create_dir(home.0.join(".ssh/conf.d/3")).unwrap();
    fs::write(
        home.0.join(".ssh/conf.d/4"),
        b"Host four\n# caf\xe9\nHost caf\xe9",
    )
    .unwrap();
    home.write("full", "Host full");
    let full = home
        .0
        .join("full")
        .display()
        .to_string()
        .replace("[a]", "?a?");
    home.write(
        ".ssh/config",
        &format!("Include conf.d/** ~/more missing \"{full}\"\nHost last"),
    );
    let entries = load(&home.0).unwrap();
    assert_eq!(
        aliases(&entries),
        ["one", "two", "four", "more", "full", "last"]
    );
}

#[test]
fn files_that_include_each_other_come_to_an_end() {
    let home = Home::new("hosts-loop");
    for n in 0..20 {
        home.write(
            &format!(".ssh/conf.d/{n}"),
            &format!("Host h{n}\nInclude conf.d/*"),
        );
    }
    home.write(".ssh/config", "Include conf.d/*\nHost last");
    let entries = load(&home.0).unwrap();
    assert_eq!(entries.last().unwrap().alias, "last");

    for n in 0..600 {
        home.write(&format!(".ssh/conf.d/{n}"), &format!("Host h{n}"));
    }
    let count = load(&home.0).unwrap().len();
    assert!(
        (400..=512).contains(&count),
        "{count}: small files count too"
    );

    home.write(".ssh/config", &"#".repeat(1024 * 1024 + 1));
    assert!(load(&home.0).is_err());
    fs::remove_file(home.0.join(".ssh/config")).unwrap();
    fs::create_dir(home.0.join(".ssh/config")).unwrap();
    assert!(load(&home.0).is_err());
}

/// Reading a pipe would wait for someone to write.
#[cfg(unix)]
#[test]
fn only_files_are_read() {
    let home = Home::new("hosts-pipe");
    let pipe = home.0.join(".ssh/conf.d/pipe");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(pipe)
            .status()
            .unwrap()
            .success()
    );
    home.write(".ssh/config", "Include conf.d/*\nHost last");
    assert_eq!(aliases(&load(&home.0).unwrap()), ["last"]);
}

proptest! {
    #[test]
    fn every_host_found_can_be_used(text in "(Host|Include|Port|User|[ =\"'\\\\#\n*!-]|[a-z]|\\PC){0,60}") {
        for entry in alone(&text) {
            prop_assert!(host(&entry.alias).checked().is_ok());
        }
    }
}
