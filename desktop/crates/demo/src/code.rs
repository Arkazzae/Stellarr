//! Markdown fences follow web's fencedCode. Never execute or load language code.
use super::*;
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
impl ChatScene {
    pub(super) fn indent(&mut self, reverse: bool) {
        self.editor_mut().indent(reverse)
    }
}
impl Draft {
    pub(super) fn indent(&mut self, reverse: bool) {
        let d = self;
        let sel = d.selection();
        if sel.is_empty() && !reverse {
            d.insert_limited("    ", 300_000);
            return;
        }
        let start = d.body[..sel.start].rfind('\n').map_or(0, |i| i + 1);
        let mut out = String::new();
        for row in d.body[start..sel.end].split_inclusive('\n') {
            if reverse {
                let trim = row.bytes().take(4).take_while(|&b| b == b' ').count();
                out.push_str(&row[trim..]);
            } else {
                out.push_str("    ");
                out.push_str(row);
            }
        }
        if d.body.len() - (sel.end - start) + out.len() <= 300_000 {
            d.body.replace_range(start..sel.end, &out);
            d.caret = start + out.len();
            d.anchor = (!sel.is_empty()).then_some(start);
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
                format!("{long}rust\n@everyone\n    let x = 1;\n{marker}\n{long}")
            ))
        );
        // Words typed while the send waits outlive it, and the code mode
        // goes with the message, as on the web.
        scene.event(Event::Text("!".into()), 0);
        scene.finish_send(0, None);
        assert_eq!(scene.room().draft.body, "!");
        assert_eq!(scene.room().language(), None);
    }
}
