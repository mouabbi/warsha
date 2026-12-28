//! How the changes of a repository are written on the screen.

/// More of a line helps nobody, and each letter costs time.
const LONGEST: usize = 2000;
const TAB: usize = 4;

/// A line of a file as it can be drawn. Signs that are not seen, or that change the direction of
/// the text after them, get a sign that is seen: code could look like something else otherwise.
pub fn shown_line(text: &str) -> String {
    let mut shown = String::with_capacity(text.len().min(LONGEST));
    let (mut count, mut before) = (0, None);
    // The end of a line in a file of Windows.
    for c in text.strip_suffix('\r').unwrap_or(text).chars() {
        if count >= LONGEST {
            shown.push('…');
            break;
        }
        match c {
            '\t' => {
                before = Some(c);
                let spaces = TAB - count % TAB;
                shown.extend(std::iter::repeat_n(' ', spaces));
                count += spaces;
                continue;
            }
            c if c.is_control() || is_hidden(before, c) => shown.push(char::REPLACEMENT_CHARACTER),
            c => shown.push(c),
        }
        before = Some(c);
        count += 1;
    }
    shown
}

/// Whether nobody would see this sign, or it changes what is seen after it.
fn is_hidden(before: Option<char>, c: char) -> bool {
    match c {
        // Persian, languages of India and emoji need these two between their signs.
        '\u{200c}' | '\u{200d}' => before.is_none_or(|before| before.is_ascii()),
        // It makes a picture of the sign before.
        '\u{fe0f}' => before.is_none_or(char::is_alphabetic),
        _ => matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}'
            | '\u{fe00}'..='\u{fe0e}' | '\u{feff}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e0fff}'),
    }
}

/// The name of a file, and the folder that it is in, both as they can be drawn.
pub fn name_and_folder(path: &str) -> (String, String) {
    // Git writes a folder with a `/` at its end.
    let end = path.trim_end_matches('/').len();
    let start = path[..end].rfind('/').map_or(0, |at| at + 1);
    let folder = path[..start].trim_end_matches('/');
    (shown_line(&path[start..]), shown_line(folder))
}
