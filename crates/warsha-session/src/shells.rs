//! How to start shells so that they tell the terminal where they are, without a change to the
//! files of the user (F02).

/// Runs after the profile, whose prompt stays: this one calls it, and adds the folder as OSC 9;9
/// and the start of the prompt as OSC 133;A.
/// It needs no quotes and only what PowerShell also allows on locked PCs.
const PROMPT: &str = concat!(
    "$global:WarshaPrompt = $function:prompt; ",
    "function global:prompt { ",
    // First, so that it still sees in `$?` whether the last command worked.
    "$text = @(& $global:WarshaPrompt); ",
    // What PowerShell shows for a prompt that says nothing.
    "if ($text.Count -and $text[0]) { $text = $text[0] } else { $text = 'PS>' } ",
    "$place = $ExecutionContext.SessionState.Path.CurrentLocation; ",
    "if ($place.Provider.Name -eq 'FileSystem') { ",
    "$text = [string][char]27 + ']9;9;' + $place.ProviderPath + [char]27 + '\\' + $text } ",
    // The start of a prompt says that the program before it ended.
    "[string][char]27 + ']133;A' + [char]27 + '\\' + $text }",
);

/// Arguments for PowerShell 5 and 7.
pub fn powershell() -> Vec<String> {
    with_script(PROMPT.to_owned())
}

/// The same, and it runs this program first. When the program ends, the shell is still there.
pub fn powershell_with(program: &str) -> Vec<String> {
    with_script(format!("{PROMPT}; & {}", quote(program)))
}

fn with_script(script: String) -> Vec<String> {
    let mut arguments = ["-NoLogo", "-NoExit", "-Command"]
        .map(String::from)
        .to_vec();
    arguments.push(script);
    arguments
}

/// A text that PowerShell takes as it is. Curly quotes end a text there too.
fn quote(text: &str) -> String {
    let mut quoted = String::from("'");
    for c in text.chars() {
        if matches!(c, '\'' | '\u{2018}'..='\u{201b}') {
            quoted.push(c);
        }
        quoted.push(c);
    }
    quoted + "'"
}
