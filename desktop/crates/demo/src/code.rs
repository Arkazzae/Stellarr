//! Markdown fences follow web's fencedCode. Never execute or load language code.
pub(crate) mod languages;
pub(crate) mod tokens;
use super::*;
use std::ops::Range;
use stellarr_ui::text::{Face, LineBox, centred};

pub(super) const LANGUAGES: &[&str] = &[
    "", "rust", "ts", "js", "python", "json", "sql", "html", "css", "bash", "go", "java", "cpp",
    "c", "csharp", "swift", "kotlin", "php", "ruby", "yaml", "toml",
];

pub(super) fn fenced(lang: &str, source: &str) -> String {
    let used: std::collections::BTreeSet<_> = source
        .lines()
        .filter_map(|line| {
            let run = line.trim_end_matches([' ', '\t']);
            (run.len() >= 3 && run.bytes().all(|b| b == b'`')).then_some(run.len())
        })
        .collect();
    let mut n = 3;
    while used.contains(&n) {
        n += 1;
    }
    let fence = "`".repeat(n);
    format!("{fence}{lang}\n{source}\n{fence}")
}

/// The place of a kept draft's language: one this app does not know is left
/// to a guess.
pub(super) fn kept(lang: &str) -> usize {
    let known = LANGUAGES.iter().position(|l| *l == lang);
    known.unwrap_or_default()
}

impl Room {
    pub(super) fn language(&self) -> Option<&'static str> {
        self.code.map(|i| LANGUAGES[i])
    }
    pub(super) fn content(&self) -> String {
        match self.language() {
            Some(lang) => fenced(lang, &self.draft.body),
            None => self.draft.body.clone(),
        }
    }
}

impl ChatScene {
    pub(super) fn toggle_code(&mut self) {
        let r = &mut self.rooms[self.active];
        r.code = if r.code.is_none() { Some(0) } else { None };
        self.shell.format = false;
        self.focus.focused = Some(Control::Input);
        self.relayout();
    }
    /// The language of the code in the field on screen, if it holds code.
    pub(super) fn source(&self) -> Option<&'static str> {
        if self.social.open {
            self.social.language()
        } else {
            self.room().language()
        }
    }
    /// The code's language at `r`, and the key that sends it, up to `right`.
    pub(super) fn paint_code_header(&self, s: &mut Surface, r: Rect, right: i32) {
        let lang = self.source().unwrap_or_default();
        s.rounded(r, 7, SOFT);
        // The quiet picker's label is 13 px at 550 and the key hint 12 px.
        view::label_face(
            s,
            r.x + 10,
            r.y + centred(13, r.height),
            r.x + r.width as i32 - 5,
            if lang.is_empty() {
                tr!("Kod  ▾", "Code  ▾", "Code  ▾")
            } else {
                lang
            },
            Face::new(13, 550),
            LILAC,
        );
        let key = if cfg!(target_os = "macos") {
            "Cmd"
        } else {
            "Ctrl"
        };
        view::label(
            s,
            r.x + r.width as i32 + 10,
            r.y + centred(12, r.height),
            right,
            &tr_fmt!(
                "{key} + Enter · Wyślij",
                "{key} + Enter · Send",
                "{key} + Enter · Senden"
            ),
            12,
            DIM,
        );
    }
}

// Bounded, single pass, lossless coloring of visible lines. Unknown languages
// remain readable. Lexical state deliberately ends at the visual line.
pub(super) fn highlight(
    s: &mut Surface,
    x: i32,
    y: impl Into<LineBox>,
    mut line: &str,
    size: u32,
    lang: &str,
) {
    use stellarr_ui::text::mono::{draw, draw_run, run_advance};
    let y = y.into();
    if lang.is_empty() || line.len() > 4096 {
        draw(s, x, y, line, size, INK);
        return;
    }
    let mut pen = i64::from(x) << 6;
    while !line.is_empty() {
        let c = line.chars().next().unwrap();
        let hash = matches!(
            lang,
            "python" | "py" | "bash" | "sh" | "ruby" | "rb" | "yaml" | "toml"
        );
        let (n, color) = if (hash && c == '#')
            || (lang == "sql" && line.starts_with("--"))
            || (!hash && line.starts_with("//"))
        {
            (line.len(), DIM)
        } else if matches!(c, '"' | '\'' | '\u{60}') {
            let mut end = line.len();
            let mut escaped = false;
            for (i, ch) in line.char_indices().skip(1) {
                if !escaped && ch == c {
                    end = i + ch.len_utf8();
                    break;
                }
                escaped = !escaped && ch == '\\';
            }
            (end, MINT)
        } else if c.is_alphanumeric() || c == '_' {
            let n = line
                .find(|ch: char| !ch.is_alphanumeric() && ch != '_')
                .unwrap_or(line.len());
            let word = &line[..n];
            let color = match word {
                "def" | "fn" | "async" | "await" | "pub" | "const" | "let" | "var" | "static"
                | "class" | "struct" | "enum" | "impl" | "interface" | "if" | "elif" | "else"
                | "for" | "while" | "loop" | "match" | "case" | "switch" | "in" | "import"
                | "use" | "from" | "mut" | "return" | "break" | "continue" | "function"
                | "export" | "new" | "SELECT" | "FROM" | "WHERE" | "JOIN" | "ORDER" | "BY" => LILAC,
                "true" | "false" | "null" | "True" | "False" | "None" | "nil" => RED,
                _ if c.is_ascii_digit() => RED,
                _ if line[n..].starts_with('(') => MINT,
                _ => INK,
            };
            (n, color)
        } else {
            (c.len_utf8(), BODY)
        };
        draw_run(s, pen, y, &line[..n], size, color);
        pen += run_advance(&line[..n], size) as i64;
        line = &line[n..];
    }
}
/// `indentCode`: what Tab, or Shift+Tab with `out`, makes of the lines that
/// `sel` touches: the range that is replaced, what stands there then and what
/// is selected after it. None when nothing changes.
fn indented(
    text: &str,
    sel: Range<usize>,
    out: bool,
) -> Option<(Range<usize>, String, Range<usize>)> {
    const STEP: &str = "  ";
    if sel.is_empty() && !out {
        let at = sel.start + STEP.len();
        return Some((sel, STEP.into(), at..at));
    }
    let from = text[..sel.start].rfind('\n').map_or(0, |i| i + 1);
    // A selection that ends where a line begins leaves that line alone.
    let ends = !sel.is_empty() && text[..sel.end].ends_with('\n');
    let last = sel.end - usize::from(ends);
    let to = text[last..].find('\n').map_or(text.len(), |i| last + i);
    let old = &text[from..to];
    let alone = !old.contains('\n');
    let (mut new, mut picked, mut at) = (String::new(), sel.clone(), from);
    for line in old.split('\n') {
        if at > from {
            new.push('\n')
        }
        if out {
            let less = match line {
                l if l.starts_with(STEP) => STEP.len(),
                l => usize::from(l.starts_with([' ', '\t'])),
            };
            picked.start -= less.min(sel.start.saturating_sub(at));
            picked.end -= less.min(sel.end.saturating_sub(at));
            new.push_str(&line[less..]);
        } else {
            // A blank line among others would only gain spaces at its end.
            if alone || !line.trim().is_empty() {
                picked.start += STEP.len() * usize::from(sel.start > at);
                picked.end += STEP.len() * usize::from(sel.end >= at);
                new.push_str(STEP);
            }
            new.push_str(line);
        }
        at += line.len() + 1;
    }
    (new != old).then_some((from..to, new, picked))
}
impl ChatScene {
    pub(super) fn indent(&mut self, reverse: bool) {
        self.editor_mut().indent(reverse)
    }
}
impl Draft {
    pub(super) fn indent(&mut self, reverse: bool) {
        let d = self;
        let Some((range, text, picked)) = indented(&d.body, d.selection(), reverse) else {
            return;
        };
        if d.body.len() - range.len() + text.len() <= 300_000 {
            d.remember();
            d.change(range, &text);
            d.leave(picked)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn code_is_room_scoped_and_uses_a_fence_that_the_source_cannot_close() {
        let mut scene = ChatScene::connected(
            320,
            620,
            "Serwer".into(),
            "Ja".into(),
            vec!["a".into(), "b".into()],
        );
        scene.activate(Control::CodeMode);
        scene.activate(Control::Language);
        scene.event(Event::Text("@everyone".into()), 0);
        scene.event(Event::Key(Key::Enter), 0);
        scene.event(Event::Tab { reverse: false }, 0);
        scene.event(Event::Text("let x = 1;\n".into()), 0);
        let marker = "`".repeat(3);
        scene.event(Event::Text(marker.clone()), 0);
        assert!(scene.take_action().is_none());
        assert_eq!(scene.rooms[1].language(), None);
        scene.event(Event::Key(Key::Submit), 0);
        let long = "`".repeat(4);
        assert_eq!(
            scene.take_action(),
            Some(Action::Send(
                0,
                format!("{long}rust\n@everyone\n  let x = 1;\n{marker}\n{long}")
            ))
        );
        // Words typed while the send waits outlive it, and the code mode
        // goes with the message, as on the web.
        scene.event(Event::Text("!".into()), 0);
        scene.finish_send(0, None);
        assert_eq!(scene.room().draft.body, "!");
        assert_eq!(scene.room().language(), None);
    }

    #[test]
    fn tab_moves_every_touched_line_by_two_spaces_and_back() {
        let done = |text: &str, sel, out| {
            indented(text, sel, out).map(|(range, new, picked)| {
                let mut text = text.to_owned();
                text.replace_range(range, &new);
                (text, picked)
            })
        };
        let some = |text: &str, sel| Some((text.to_owned(), sel));
        assert_eq!(done("ab", 1..1, false), some("a  b", 3..3));
        // From the middle of one line to the start of the third, which stays.
        assert_eq!(
            done("ab\n\ncd\nef", 1..7, false),
            some("  ab\n\n  cd\nef", 3..11)
        );
        assert_eq!(done("ab\ncd", 0..4, false), some("  ab\n  cd", 0..8));
        // A tab, two spaces or the one there is come off, and no more.
        assert_eq!(done("\ta\n   b\n c", 2..10, true), some("a\n b\nc", 1..6));
        assert_eq!(done("  a", 1..1, true), some("a", 0..0));
        assert_eq!(done("a\nb", 0..3, true), None);
    }

    #[test]
    fn an_indent_is_taken_back_in_one_step() {
        let mut scene =
            ChatScene::connected(800, 600, "Serwer".into(), "Ja".into(), vec!["a".into()]);
        scene.activate(Control::CodeMode);
        scene.event(Event::Text("a\nb".into()), 0);
        scene.event(Event::Key(Key::SelectAll), 0);
        scene.event(Event::Tab { reverse: false }, 0);
        assert_eq!(scene.room().draft.body, "  a\n  b");
        scene.event(Event::Key(Key::Undo), 0);
        assert_eq!(scene.room().draft.body, "a\nb");
    }
}
