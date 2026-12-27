//! Notes what a program reports about itself, for the test files of task T03.
//!
//! Titles, messages, folders and names can be private, so a note holds only their length. The
//! first sign of a title stays when it is a symbol: some agents show their work with it.

use crate::engine::Happened;
use crate::status::{PromptMark, SUPPORT_REPLY, StatusEvent};

/// One line for the record, or nothing for what is no report. Within one piece of output, titles
/// and bells come after the other reports.
pub fn note(happened: &Happened) -> Option<String> {
    Some(match happened {
        // The engine answers this question by itself.
        Happened::Reply(reply) if reply == SUPPORT_REPLY => "support query, answered".into(),
        Happened::Reply(_) => return None,
        Happened::Bell => "bell".into(),
        Happened::Title(None) => "title default".into(),
        Happened::Title(Some(title)) => {
            match title.chars().next().filter(|sign| is_symbol(*sign)) {
                Some(sign) => format!("title {} sign={sign}", length(title)),
                None => format!("title {}", length(title)),
            }
        }
        Happened::Status(event) => status(event),
    })
}

fn status(event: &StatusEvent) -> String {
    match event {
        StatusEvent::Folder(folder) => {
            let host = if folder.host.is_some() {
                " with host"
            } else {
                ""
            };
            format!("folder {}{host}", length(&folder.path))
        }
        StatusEvent::Notification { title, body } => {
            format!(
                "notification title={} body={}",
                optional(title),
                length(body)
            )
        }
        StatusEvent::Program(report) => format!(
            "program {:?} id={} app={} title={} message={}",
            report.state,
            optional(&report.id),
            optional(&report.app),
            optional(&report.title),
            optional(&report.message),
        ),
        // A program can report any number as its exit code.
        StatusEvent::Prompt(PromptMark::CommandEnd { exit: Some(code) })
            if !(0..=255).contains(code) =>
        {
            "prompt CommandEnd { exit: other }".into()
        }
        // These hold only small numbers and fixed words.
        StatusEvent::Progress(progress) => format!("progress {progress:?}"),
        StatusEvent::Prompt(mark) => format!("prompt {mark:?}"),
        StatusEvent::SupportQuery => "support query".into(),
        StatusEvent::Reset => "reset".into(),
    }
}

/// Stars, arrows, braille and emoji, but no signs that are invisible or change the text around.
fn is_symbol(sign: char) -> bool {
    matches!(sign, '*' | '·' | '•' | '\u{2190}'..='\u{2bff}' | '\u{1f300}'..='\u{1faff}')
}

fn length(text: &str) -> String {
    format!("<{}>", text.chars().count())
}

fn optional(text: &Option<String>) -> String {
    text.as_deref().map_or("-".into(), length)
}
