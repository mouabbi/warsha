use warsha_core::titles::title;

#[test]
fn the_path_of_a_shell_becomes_its_name() {
    let path = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
    assert_eq!(title(Some(path), "powershell.exe"), "PowerShell");
    let elevated = format!("Administrator: {path}");
    assert_eq!(title(Some(&elevated), "powershell.exe"), "PowerShell");
    let french = format!("Administrateur : {path}");
    assert_eq!(title(Some(&french), "powershell.exe"), "PowerShell");
    assert_eq!(
        title(Some(r"C:\WINDOWS\system32\CMD.EXE"), "x"),
        "Command Prompt"
    );
    assert_eq!(title(Some(r"D:\tools\lazygit.exe"), "x"), "lazygit");
}

#[test]
fn git_bash_has_a_short_title() {
    assert_eq!(title(Some("MINGW64:/c/Users/me"), "x"), "Git Bash");
    assert_eq!(title(Some("UCRT64:~"), "x"), "Git Bash");
    assert_eq!(title(Some("MSYS: a build"), "x"), "MSYS: a build");
}

#[test]
fn a_title_of_a_program_stays() {
    assert_eq!(title(Some("✳ Fix the tests"), "claude"), "✳ Fix the tests");
    assert_eq!(title(Some("run C:\\a\\b.exe"), "pwsh"), "run C:\\a\\b.exe");
    assert_eq!(title(Some("build.exe"), "pwsh"), "build.exe");
    let building = r"Building: C:\out\app.exe";
    assert_eq!(title(Some(building), "pwsh"), building);
}

#[test]
fn without_a_title_the_program_gives_the_name() {
    assert_eq!(title(None, "powershell.exe"), "PowerShell");
    assert_eq!(title(Some("  "), "/usr/bin/bash"), "Bash");
    assert_eq!(title(None, "éé"), "éé");
    assert_eq!(title(None, ".exe"), "Terminal");
    assert_eq!(title(None, ""), "Terminal");
}

#[test]
fn a_title_cannot_break_the_text_around_it() {
    assert_eq!(
        title(Some("a\nb\u{202e}\u{2028}\u{2029}\u{61c}c\u{7}"), "x"),
        "abc"
    );
    assert_eq!(title(Some(&"é".repeat(5000)), "x").chars().count(), 120);
}

#[test]
fn folders_have_short_names() {
    use warsha_core::titles::folder;
    let home = Some(r"C:\Users\Me");
    assert_eq!(folder(r"C:\work\api", home), "api");
    assert_eq!(folder(r"C:\work\api\", home), "api");
    assert_eq!(folder(r"c:\users\me", home), "~");
    assert_eq!(folder(r"C:\Users\Me\api", home), "api");
    assert_eq!(folder(r"C:\Users\Me", None), "Me");
    assert_eq!(folder("D:\\", home), "D:\\");
    assert_eq!(folder("D:\\a\u{202e}b", home), "ab");
}
