//! Single-line markup. Keep the unformatted path allocation free and wrap the
//! original source to keep line breaks stable between editing and display.
use super::*;

fn span(line: &str) -> Option<(&str, &str, &str, &str)> {
    for (i, c) in line.match_indices(['*', '_', '~', '`']) {
        let before = &line[..i];
        let tail = &line[i..];
        if before.ends_with('\\') || (c == "_" && before.ends_with(char::is_alphanumeric)) {
            continue;
        }
        let marker = match c {
            "*" if tail.starts_with("**") => "**",
            "_" if tail.starts_with("__") => "__",
            "~" if tail.starts_with("~~") => "~~",
            "~" => continue,
            _ => c,
        };
        let rest = &tail[marker.len()..];
        if rest.starts_with(char::is_whitespace) {
            continue;
        }
        if let Some((body, after)) = rest.split_once(marker)
            && !body.is_empty()
            && !body.ends_with(char::is_whitespace)
            && !(c == "_" && after.starts_with(char::is_alphanumeric))
        {
            return Some((before, marker, body, after));
        }
    }
    None
}

pub(super) fn line(s: &mut Surface, mut x: i32, y: i32, mut line: &str, size: u32) {
    while let Some((before, marker, body, after)) = span(line) {
        draw(s, x, y, before, size, INK);
        x += width(before, size) as i32;
        let w = width(body, size);
        match marker {
            "`" => {
                s.rounded(Rect::new(x - 2, y - 1, w + 4, 21), 4, PANEL);
                draw(s, x, y, body, size, LILAC);
            }
            "~~" => {
                draw(s, x, y, body, size, BODY);
                s.fill(Rect::new(x, y + 10, w, 1), BODY);
            }
            "**" | "__" => {
                draw(s, x, y, body, size, INK);
                draw(s, x + 1, y, body, size, INK);
            }
            _ => {
                for strip in 0..4 {
                    s.with_clip(Rect::new(x - 2, y + 5 * strip, w + 6, 5), |s| {
                        draw(s, x + 2 - strip, y, body, size, INK)
                    });
                }
            }
        }
        line = after;
        x += w as i32;
    }
    draw(s, x, y, line, size, INK);
}
#[test]
fn markers() {
    assert_eq!(span("a **bc** d"), Some(("a ", "**", "bc", " d")));
    assert_eq!(span("snake_case_name"), None);
    assert_eq!(span("ż ~~ł~~"), Some(("ż ", "~~", "ł", "")));
    assert_eq!(span("x * y * z"), None);
}
