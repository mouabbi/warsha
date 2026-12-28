//! How the changes of a repository are written on the screen.

/// More of a line helps nobody, and each letter costs time.
const LONGEST: usize = 2000;
const TAB: usize = 4;

/// A line of a file as it can be drawn. Signs that are not seen, or that change the direction of
/// the text after them, get a sign that is seen: code could look like something else otherwise.
pub fn shown_line(text: &str) -> String {
    let mut shown = String::with_capacity(text.len().min(LONGEST));
    let mut count = 0;
    // The end of a line in a file of Windows.
    for c in text.strip_suffix('\r').unwrap_or(text).chars() {
        if count >= LONGEST {
            shown.push('…');
            break;
        }
        match c {
            '\t' => {
                let spaces = TAB - count % TAB;
                shown.extend(std::iter::repeat_n(' ', spaces));
                count += spaces;
                continue;
            }
            c if c.is_control() || is_hidden(c) => shown.push(char::REPLACEMENT_CHARACTER),
            c => shown.push(c),
        }
        count += 1;
    }
    shown
}

fn is_hidden(c: char) -> bool {
    matches!(c, '\u{61c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

/// The name of a file, and the folder that it is in, both as they can be drawn.
pub fn name_and_folder(path: &str) -> (String, String) {
    // Git writes a folder with a `/` at its end.
    let end = path.trim_end_matches('/').len();
    let start = path[..end].rfind('/').map_or(0, |at| at + 1);
    let folder = path[..start].trim_end_matches('/');
    (shown_line(&path[start..]), shown_line(folder))
}
