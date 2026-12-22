//! What the formatting buttons do to a draft: `toggleMarker` of the web's
//! `composerText.ts`. A marker goes round the selection, or away when it is
//! there already, and the same words stay selected.
use std::ops::Range;

/// A draft after an edit, and what is selected in it.
type Edit = (String, Range<usize>);

fn blank(c: Option<char>) -> bool {
    c.is_none_or(|c| c.is_whitespace() || c == '\u{feff}')
}
fn sign(c: Option<char>) -> bool {
    c.is_some_and(|c| !c.is_alphanumeric() && !blank(Some(c)) && !joins(c))
}
/// Marks that belong to the letter before them.
fn joins(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}' | '\u{200c}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}')
}
/// How many of `mark` stand right before `at`, and right after it.
fn run_before(text: &str, at: usize, mark: char) -> usize {
    text[..at].chars().rev().take_while(|c| *c == mark).count()
}
fn run_after(text: &str, at: usize, mark: char) -> usize {
    text[at..].chars().take_while(|c| *c == mark).count()
}

/// Whether `long` marks put in at `at` begin or end a span by CommonMark's
/// flanking rules, together with those already there.
fn opens(text: &str, at: usize, mark: char, long: usize) -> bool {
    let run = run_before(text, at, mark);
    let before = text[..at - run].chars().next_back();
    let after = text[at..].chars().next();
    let flank = !blank(after) && (!sign(after) || blank(before) || sign(before));
    flank && (mark != '~' || run + long == 2)
}
fn closes(text: &str, at: usize, mark: char, long: usize) -> bool {
    let run = run_after(text, at, mark);
    let before = text[..at].chars().next_back();
    let after = text[at + run..].chars().next();
    let flank = !blank(before) && (!sign(before) || blank(after) || sign(after));
    flank && (mark != '~' || run + long == 2)
}

/// The marker's own character, escaped where it would end the span early.
fn escaped(text: &str, mark: char) -> String {
    let mut out = String::with_capacity(text.len());
    let mut slashes = 0;
    for c in text.chars() {
        if c == '\\' {
            slashes += 1;
        } else {
            if c == mark && slashes % 2 == 0 {
                out.push('\\');
            }
            slashes = 0;
        }
        out.push(c);
    }
    // An odd one at the end would escape the marker after it.
    if slashes % 2 == 1 {
        out.push('\\');
    }
    out
}

/// Puts `marker` round the words `sel` selects in `text`, or takes it off.
pub(super) fn toggle(text: &str, sel: Range<usize>, marker: &str) -> Edit {
    let Some(mark) = marker.chars().next() else {
        return (text.into(), sel);
    };
    if mark == '`' {
        return toggle_code(text, sel);
    }
    let (before, after) = (&text[..sel.start], &text[sel.end..]);
    let picked = &text[sel.clone()];
    if let Some(head) = before.strip_suffix(marker)
        && let Some(tail) = after.strip_prefix(marker)
    {
        let inner = picked.replace(&format!("\\{mark}"), &mark.to_string());
        let end = head.len() + inner.len();
        return (format!("{head}{inner}{tail}"), head.len()..end);
    }
    // White space stays outside: beside it a marker begins nothing.
    let mut start = sel.end - picked.trim_start().len();
    let mut end = start + text[start..sel.end].trim_end().len();
    if start == end {
        let at = sel.start + marker.len();
        return (format!("{before}{marker}{marker}{picked}{after}"), at..at);
    }
    // Punctuation can't be marked alone against a word, so the span grows to
    // the letter beside it rather than leave stars that show.
    if mark != '|' {
        let long = marker.len();
        while start > 0 && !opens(text, start, mark, long) {
            let run = run_before(text, start, mark);
            let letter = text[..start].chars().next_back().map_or(1, char::len_utf8);
            start -= run.max(letter);
        }
        while end < text.len() && !closes(text, end, mark, long) {
            let run = run_after(text, end, mark);
            let letter = text[end..].chars().next().map_or(1, char::len_utf8);
            end += run.max(letter);
        }
    }
    let core = escaped(&text[start..end], mark);
    let at = start + marker.len();
    let to = at + core.len();
    let (head, tail) = (&text[..start], &text[end..]);
    (format!("{head}{marker}{core}{marker}{tail}"), at..to)
}

/// Inline code: its fence is longer than any run of backticks inside, with a
/// space where one would touch it.
fn toggle_code(text: &str, sel: Range<usize>) -> Edit {
    let (before, after) = (&text[..sel.start], &text[sel.end..]);
    let code = &text[sel.clone()];
    for pad in ["", " "] {
        if let Some(left) = before.strip_suffix(pad)
            && let Some(right) = after.strip_prefix(pad)
        {
            let fence = run_before(left, left.len(), '`');
            if fence > 0 && fence == run_after(right, 0, '`') {
                let start = left.len() - fence;
                let body = format!("{}{code}{}", &left[..start], &right[fence..]);
                return (body, start..start + code.len());
            }
        }
    }
    let longest = code
        .split(|c: char| c != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    let spaced = code.starts_with(' ') && code.ends_with(' ') && code.contains(|c: char| c != ' ');
    let pad = if code.starts_with('`') || code.ends_with('`') || spaced {
        " "
    } else {
        ""
    };
    let at = before.len() + fence.len() + pad.len();
    (
        format!("{before}{fence}{pad}{code}{pad}{fence}{after}"),
        at..at + code.len(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(source: &str, sel: Range<usize>, marker: &str) -> String {
        toggle(source, sel, marker).0
    }

    /// The web's own cases, `composerText.test.ts`.
    #[test]
    fn markers_go_round_the_words_that_can_carry_them() {
        for (source, sel, marker, want) in [
            ("  foo  ", 0..7, "**", "  **foo**  "),
            ("  foo  ", 0..7, "`", "`   foo   `"),
            ("wording", 1..4, "~~", "w~~ord~~ing"),
            ("foo.bar", 3..6, "**", "fo**o.ba**r"),
            ("foo.bar", 2..4, "**", "fo**o.b**ar"),
            ("foo.bar", 3..4, "**", "fo**o.b**ar"),
            ("foo.bar", 3..6, "||", "foo||.ba||r"),
            ("foo.bar", 3..6, "`", "foo`.ba`r"),
            ("a**b", 0..4, "**", "**a\\*\\*b**"),
            ("a\\", 0..2, "*", "*a\\\\*"),
            ("a`b", 0..3, "`", "``a`b``"),
            ("`foo`", 0..5, "`", "`` `foo` ``"),
            ("a   b", 1..4, "~~", "a~~~~   b"),
            // A letter of more than a byte beside what is selected.
            ("żół.w", 6..7, "**", "żó**ł.w**"),
        ] {
            assert_eq!(text(source, sel.clone(), marker), want, "{source} {marker}");
        }
    }

    #[test]
    fn a_second_press_takes_the_marker_off_again() {
        for marker in ["**", "*", "~~", "||", "`"] {
            for (source, sel) in [
                ("middle", 0..6),
                ("  foo  ", 0..7),
                ("a foo b", 1..6),
                ("Ocena!", 0..6),
                ("wording", 1..4),
                ("foo.bar", 3..6),
                ("a**b", 0..4),
                ("ab", 1..1),
            ] {
                let (once, picked) = toggle(source, sel, marker);
                assert_eq!(text(&once, picked, marker), source, "{once}");
            }
        }
        let (body, caret) = toggle("ab", 1..1, "**");
        assert_eq!((body.as_str(), caret), ("a****b", 3..3));
    }
}
