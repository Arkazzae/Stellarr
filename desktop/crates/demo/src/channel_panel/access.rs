//! Keyboard entry and screen reader nodes for the channel panel: the five
//! tabs, the close button, the search field without its value, one button per
//! result and the current notice. Free text passes the channel row filter.
use super::list::{Kind, Target};
use super::materials::Item;
use super::*;
use crate::accessibility::{Snapshot, Target as Node, public_text};
use accesskit::{Live, Role};

impl ChatScene {
    /// The open list panel holds the keyboard, not the shell.
    pub(crate) fn panel_has_focus(&self) -> bool {
        self.panel.open && !self.panel.reading() && self.panel.focused
    }
    pub(crate) fn blur_panel(&mut self) {
        self.panel.focused = false;
        self.panel.keyboard = false;
    }
    /// Moves the keyboard to `t`, as Tab from the shell or a screen reader
    /// does. Every tab is a target; other controls must be on screen.
    pub(crate) fn focus_panel(&mut self, t: Target) -> bool {
        let valid =
            matches!(t, Target::Tab(n) if n < tabs().len()) || self.panel_targets().contains(&t);
        if !self.panel.open || self.panel.reading() || !valid {
            return false;
        }
        self.focus = Focus::default();
        let p = &mut self.panel;
        p.focused = true;
        p.keyboard = true;
        p.down = None;
        p.focus = Some(t);
        self.reveal_panel_target(t);
        true
    }
    /// Tab past the last shell control enters the docked panel at its first
    /// control, Shift+Tab past the first one at its last.
    pub(crate) fn tab_into_panel(&mut self, reverse: bool) -> bool {
        if self.panel.reading() {
            return self.tab_into_thread(reverse);
        }
        if !self.panel.docked(self.geometry.w) {
            return false;
        }
        let targets = self.panel_targets();
        let t = if reverse {
            targets.last()
        } else {
            targets.first()
        };
        t.is_some_and(|&t| self.focus_panel(t))
    }

    pub(crate) fn accessible_panel(&self, tree: &mut Snapshot) {
        let p = &self.panel;
        if !p.open || p.reading() {
            return;
        }
        let focus = if self.panel_has_focus() {
            p.focus
        } else {
            None
        };
        let hidden = tr!("Ukryto", "Hidden", "Ausgeblendet");
        let frame = self.panel_rect();
        let body = self.panel_body();
        let rects = self.tab_rects().0;
        for (n, (name, _)) in tabs().into_iter().enumerate() {
            let t = Target::Tab(n);
            tree.control(Node::Panel(t), rects[n], Role::Tab, name, focus == Some(t))
                .set_selected(p.tab == n);
        }
        let close = web!("room.closePanel");
        let t = Target::Close;
        tree.control(
            Node::Panel(t),
            self.close_rect(),
            Role::Button,
            close,
            focus == Some(t),
        );
        for t in self.panel_targets() {
            let (role, name) = match t {
                Target::Tab(_) | Target::Close => continue,
                Target::Query => (Role::SearchInput, web!("common.search").to_owned()),
                Target::Row(i) => {
                    let Some(card) = p.rows.get(i) else { continue };
                    let author = public(&card.author, hidden);
                    // Formatting, code and spoilers stay hidden, as in the
                    // transcript's rows.
                    let source = card.raw.as_ref().map_or(&card.preview, |m| &m.content);
                    let text = if inline::Rich::parse(source).is_none() {
                        public(&card.preview, hidden)
                    } else {
                        hidden
                    };
                    (Role::Button, format!("{author}, {}: {text}", card.stamp))
                }
                Target::Unpin(i) => {
                    let Some(card) = p.rows.get(i) else { continue };
                    let name = public(&card.author, hidden);
                    let label = tr_fmt!(
                        "Odepnij wiadomość od {}",
                        "Unpin message from {}",
                        "Anheftung der Nachricht von {} lösen",
                        name
                    );
                    (Role::Button, label)
                }
                Target::Item(i) => {
                    let Some(item) = p.items.get(i) else { continue };
                    (Role::Button, item_label(item, hidden))
                }
                Target::Retry => (Role::Button, web!("room.retry").to_owned()),
                Target::More => (Role::Button, web!("room.loadOlderIndex").to_owned()),
            };
            let clip = if t == Target::Query { frame } else { body };
            let Some(r) = self.panel_target_rect(t).and_then(|r| r.intersection(clip)) else {
                continue;
            };
            tree.control(Node::Panel(t), r, role, &name, focus == Some(t));
        }
        // One live region: the web marks errors as alerts and the result
        // list as polite.
        let notice = p.layout.slots.iter().find_map(|slot| match slot.kind {
            Kind::Notice(text, _) => Some((text, Live::Polite)),
            Kind::Error(text, _) => Some((text, Live::Assertive)),
            _ => None,
        });
        if let Some((text, live)) = notice {
            tree.notice(body, text, live);
        }
    }
}

fn public<'a>(text: &'a str, hidden: &'a str) -> &'a str {
    if public_text(text) { text } else { hidden }
}

/// "Name · stamp" with the name filtered; the stamp is ours.
fn when_label(when: &str, hidden: &str) -> String {
    match when.split_once(" · ") {
        Some((name, stamp)) => format!("{} · {stamp}", public(name, hidden)),
        None => when.to_owned(),
    }
}

/// A file name is read when its stem passes the filter and the extension is
/// a short word, so `trasa.gpx` is read and `example.org.txt` is hidden.
fn file_label<'a>(name: &'a str, hidden: &'a str) -> &'a str {
    let stem = match name.rsplit_once('.') {
        Some((stem, ext))
            if !stem.is_empty()
                && ext.len() <= 8
                && ext.chars().all(|c| c.is_ascii_alphanumeric()) =>
        {
            stem
        }
        _ => name,
    };
    if public_text(stem) { name } else { hidden }
}

fn item_label(item: &Item, hidden: &str) -> String {
    match item {
        Item::Tile {
            name,
            video: false,
            when,
            ..
        } => tr_fmt!(
            "Powiększ: {} ({})",
            "Zoom: {} ({})",
            "Vergrößern: {} ({})",
            file_label(name, hidden),
            when_label(when, hidden)
        ),
        Item::File {
            name,
            voice: true,
            when,
            ..
        } => tr_fmt!(
            "Odtwórz: {} ({})",
            "Play: {} ({})",
            "{} abspielen ({})",
            name,
            when_label(when, hidden)
        ),
        Item::Tile { name, when, .. } => format!(
            "{}: {} ({})",
            web!("common.download"),
            file_label(name, hidden),
            when_label(when, hidden)
        ),
        Item::File {
            name, size, when, ..
        } => format!(
            "{}: {}, {size} ({})",
            web!("common.download"),
            file_label(name, hidden),
            when_label(when, hidden)
        ),
        Item::Link { title, when, .. } => {
            format!("{} ({})", public(title, hidden), when_label(when, hidden))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_read_names_and_hide_addresses() {
        let hidden = "Ukryto";
        assert_eq!(file_label("trasa.gpx", hidden), "trasa.gpx");
        assert_eq!(file_label("example.org.txt", hidden), hidden);
        assert_eq!(file_label("token.txt", hidden), hidden);
        assert_eq!(
            when_label("Mira · 3 sty, 14:15", hidden),
            "Mira · 3 sty, 14:15"
        );
        assert_eq!(
            when_label("a@b.example · 3 sty, 14:15", hidden),
            "Ukryto · 3 sty, 14:15"
        );
        let link = Item::Link {
            href: "https://example.org/a".into(),
            title: "https://example.org/a".into(),
            domain: "example.org".into(),
            thumb: None,
            when: "Mira · 3 sty".into(),
        };
        assert_eq!(item_label(&link, hidden), "Ukryto (Mira · 3 sty)");
    }
}
