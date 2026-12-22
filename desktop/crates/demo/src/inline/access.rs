//! What a screen reader is told of a message: the words on screen, without
//! the signs that style them, as the web's page has them.
use super::*;

impl Prose {
    /// A link is its text, a server emoji its `:name:`, a covered spoiler
    /// the web's label for it, once however many styles it holds.
    pub(super) fn speak(&self, revealed: &[bool], out: &mut String) {
        let mut before = None;
        // The mark is said after the whole message.
        for run in self.runs.iter().filter(|run| !run.style.mark) {
            let covered = run.style.spoiler.filter(|&n| !revealed[n]);
            match (&run.icon, covered) {
                (_, Some(n)) if before == Some(n) => {}
                (_, Some(_)) => {
                    if before.is_some() {
                        out.push(' ');
                    }
                    out.push_str(web!("message.spoiler"));
                }
                (Some((_, name)), None) => out.extend([":", &**name, ":"]),
                (None, None) => out.push_str(&self.text[run.range.clone()]),
            }
            before = covered;
        }
    }
}

impl Rich {
    pub(crate) fn speak(&self, out: &mut String) {
        for (n, block) in self.blocks.iter().enumerate() {
            if n > 0 {
                out.push('\n');
            }
            match block {
                Block::Text(p) => p.speak(&self.revealed, out),
                Block::Code { lang, source, .. } => {
                    if lang.is_empty() {
                        out.push_str(web!("composer.command.code.label"));
                    } else {
                        out.push_str(&tr_fmt!("Kod: {lang}", "Code: {lang}", "Code: {lang}"));
                    }
                    out.push('\n');
                    out.push_str(source);
                }
            }
        }
    }
}

/// Markup as a reader hears it, every spoiler covered.
pub(crate) fn spoken(text: &str) -> String {
    let Some(rich) = Rich::parse(text, false) else {
        return text.to_owned();
    };
    let mut out = String::new();
    rich.speak(&mut out);
    out
}

impl Row {
    /// What the message says, and that it was edited. Nothing while it is
    /// being rewritten: the field in its place has the words.
    pub(crate) fn spoken_body(&self) -> String {
        let mut out = String::new();
        if self.edit.is_some() {
            return out;
        }
        match &self.rich {
            Some(rich) => rich.speak(&mut out),
            None => out.push_str(&self.body),
        }
        if self.edited {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(web!("message.edited"));
        }
        out
    }
}

/// "Name, tag, time: words", as far as each is there.
pub(crate) fn headed(head: &[&str], body: &str) -> String {
    let mut out = String::new();
    for part in head.iter().filter(|part| !part.is_empty()) {
        if !out.is_empty() {
            out.push_str(", ");
        }
        out.push_str(part);
    }
    if !body.is_empty() {
        if !out.is_empty() {
            out.push_str(": ");
        }
        out.push_str(body);
    }
    out
}
