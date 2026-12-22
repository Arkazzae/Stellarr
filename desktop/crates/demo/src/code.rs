//! Markdown fences follow web's fencedCode. Never execute or load language code.
pub(crate) mod draft;
pub(crate) mod head;
pub(crate) mod keys;
pub(crate) mod languages;
pub(crate) mod tokens;
use super::*;
pub(crate) use draft::{AsCode, Read, Trailing};
use std::ops::Range;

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
impl Draft {
    pub(super) fn indent(&mut self, reverse: bool) {
        let d = self;
        let Some((range, text, picked)) = indented(&d.body, d.selection(), reverse) else {
            return;
        };
        if d.body.len() - range.len() + text.len() <= draft::TAKEN {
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
        scene.rooms[0].draft.code.language = Some(languages::Language::Rust);
        scene.event(Event::Text("@everyone".into()), 0);
        scene.event(Event::Key(Key::Enter), 0);
        scene.event(Event::Tab { reverse: false }, 0);
        scene.event(Event::Text("let x = 1;\n".into()), 0);
        let marker = "`".repeat(3);
        scene.event(Event::Text(marker.clone()), 0);
        assert!(scene.take_action().is_none());
        assert!(!scene.rooms[1].draft.is_code());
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
        assert!(!scene.room().draft.is_code());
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
