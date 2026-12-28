//! How to start shells so that they tell the terminal where they are, without a change to the
//! files of the user (F02).

/// Runs after the profile, whose prompt stays: this one calls it, and adds the folder as OSC 9;9.
/// It needs no quotes and only what PowerShell also allows on locked PCs.
const PROMPT: &str = concat!(
    "$global:WarshaPrompt = $function:prompt; ",
    "function global:prompt { ",
    // First, so that it still sees in `$?` whether the last command worked.
    "$text = @(& $global:WarshaPrompt)[0]; ",
    // What PowerShell shows for a prompt that says nothing.
    "if (-not $text) { $text = 'PS>' } ",
    "$place = $ExecutionContext.SessionState.Path.CurrentLocation; ",
    "if ($place.Provider.Name -eq 'FileSystem') { ",
    "$text = [string][char]27 + ']9;9;' + $place.ProviderPath + [char]27 + '\\' + $text } ",
    "$text }",
);

/// Arguments for PowerShell 5 and 7.
pub fn powershell() -> Vec<String> {
    ["-NoLogo", "-NoExit", "-Command", PROMPT]
        .map(Into::into)
        .into()
}
