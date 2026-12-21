//! The picker and the swap question for a screen reader. Every card is in
//! the tree, also one scrolled out of view: moving to it scrolls it in, as
//! Tab does.
use super::super::access::{At, Lines, holder, masked, public, status, stop};
use super::*;
use crate::accessibility::Snapshot;
use accesskit::{Live, Role, Toggled};

impl ChatScene {
    pub(in crate::chat_ops::activities) fn accessible_picker(&self, tree: &mut Snapshot) {
        if let Some(card) = self.swap_card() {
            return self.accessible_swap(tree, card);
        }
        let p = self.activity.picker.as_ref().unwrap();
        let l = self.picker_layout();
        let place = if p.voice() {
            tr_fmt!("Na kanale {}", "On {}", "Auf {}", public(&p.channel))
        } else {
            web!("activities.placeSolo").to_owned()
        };
        let sheet = holder(
            tree,
            At::Sheet,
            l.sheet,
            Role::Dialog,
            web!("activities.title"),
        );
        sheet.set_description(place);
        sheet.set_modal();
        let targets = l.targets();
        // The column of categories first, then the body, as the web reads it.
        let head = |t: &Target| matches!(t, Target::Search | Target::Group(_) | Target::Close);
        for (t, r) in targets.iter().filter(|(t, _)| head(t)) {
            self.picker_stop(tree, p, &l, *t, *r);
        }
        let mut lines = Lines::default();
        if let (Some((r, _)), Some(f)) = (l.banner, &p.failure) {
            let words = format!(
                "{} {}",
                web!("activities.serverDown"),
                language::worker_message(f.reason)
            );
            status(tree, At::Status, r, &words, Live::Polite);
        }
        if let Some(t) = &l.top {
            let mut words: Vec<&str> = t.caption.into_iter().collect();
            words.extend([public(&t.name), public(&t.detail)]);
            words.extend(t.note.as_deref());
            lines.say(tree, t.rect, &words.join(", "));
        }
        if let Some(r) = l.skeleton.first() {
            status(tree, At::Notice, *r, web!("common.loading"), Live::Polite);
        }
        if let (Some(r), Some(library)) = (l.empty, &p.library) {
            let title = if p.voice() {
                web!("activities.emptyTitle")
            } else {
                web!("activities.emptySolo")
            };
            let body = match (library.viewer_is_owner, p.voice()) {
                (true, true) => web!("activities.emptyOwner"),
                (true, false) => web!("activities.emptySoloOwner"),
                _ => web!("activities.emptyOther"),
            };
            lines.say(tree, r, &format!("{title}. {body}"));
        }
        if let Some((r, _)) = l.nomatch {
            let query = public(p.query.body.trim());
            let words = tr_fmt!(
                "Nic nie pasuje do „{}”.",
                "Nothing matches “{}”.",
                "Keine Treffer für „{}“.",
                query
            );
            status(tree, At::Notice, r, &words, Live::Polite);
        }
        for (t, r) in targets.iter().filter(|(t, _)| !head(t)) {
            self.picker_stop(tree, p, &l, *t, *r);
        }
        if let (Some((r, _)), Some(library)) = (&l.note, &p.library) {
            let names: Vec<&str> = library.voice_only.iter().map(|n| n.as_str()).collect();
            lines.say(tree, *r, &masked(voice_only(&library.voice_only), &names));
        }
    }
    fn picker_stop(&self, tree: &mut Snapshot, p: &Picker, l: &Layout, t: Target, r: Rect) {
        // One out of view keeps its own box; moving to it scrolls it in.
        let r = match t {
            Target::Search | Target::Close => r,
            Target::Group(_) => l
                .strip
                .and_then(|(row, _)| r.intersection(row))
                .unwrap_or(r),
            _ => r.intersection(l.body).unwrap_or(r),
        };
        let top = l.top.as_ref().map_or("", |t| public(&t.name));
        let entry = |i: usize| p.entries().get(i);
        let label = match t {
            Target::Search => web!("activities.search").to_owned(),
            Target::Group(i) => {
                let Some(key) = p.tabs().get(i).copied() else {
                    return;
                };
                let count = p
                    .entries()
                    .iter()
                    .filter(|e| Picker::in_group(e, key))
                    .count();
                format!("{}, {count}", group_name(key))
            }
            Target::Close => web!("common.close").to_owned(),
            Target::Retry => web!("activities.retryNow").to_owned(),
            Target::Join => tr_fmt!("Dołącz do {}", "Join {}", "An {} teilnehmen", top),
            Target::Stop => tr_fmt!("Zamknij {}", "Close {}", "{} schließen", top),
            Target::Show => tr_fmt!("Wróć do {}", "Back to {}", "Zurück zu {}", top),
            Target::Clear => web!("activities.clearSearch").to_owned(),
            Target::Card(i) => {
                let Some(e) = entry(i) else { return };
                format!("{}, {}", public(&e.name), self.card_action(p, e))
            }
            Target::Solo(i) => {
                let Some(e) = entry(i) else { return };
                tr_fmt!(
                    "Uruchom {} solo, w oknie",
                    "Play {} on your own, in a window",
                    "{} allein spielen, im Fenster",
                    public(&e.name)
                )
            }
        };
        let role = if t == Target::Search {
            Role::SearchInput
        } else {
            Role::Button
        };
        let node = stop(tree, At::Picker(t), r, role, &label, p.focus == Some(t));
        match t {
            Target::Group(i) => node.set_toggled(Toggled::from(i == p.group)),
            Target::Card(i) => {
                let Some(e) = entry(i) else { return };
                let mut about = public(e.summary()).to_owned();
                if let Some(why) = p.refusal(&e.install) {
                    about = format!("{about} {}", language::worker_message(why));
                }
                node.set_description(about);
                if self.unsupported(e).is_some() {
                    node.set_disabled();
                }
            }
            _ => {}
        }
    }
    /// What a press on a card does, in the web client's words.
    fn card_action(&self, p: &Picker, e: &Entry) -> String {
        if let Some(why) = self.unsupported(e) {
            return why.to_owned();
        }
        let a = &self.activity;
        let here = a.session.as_ref().filter(|s| s.place == p.place);
        if a.launching.as_ref().is_some_and(|(_, i)| *i == e.install) {
            web!("activities.launching").to_owned()
        } else if here.is_some_and(|s| s.handle.install == e.install) {
            web!("activities.back").to_owned()
        } else if p.change && here.is_some() {
            web!("activities.swap").to_owned()
        } else if p.voice() {
            tr_fmt!(
                "Uruchom na kanale {}",
                "Start on {}",
                "Auf {} starten",
                public(&p.channel)
            )
        } else {
            web!("activities.launchSolo").to_owned()
        }
    }
    fn accessible_swap(&self, tree: &mut Snapshot, card: swap::Card) {
        let p = self.activity.picker.as_ref().unwrap();
        let Some(swap) = &p.swap else { return };
        let others = self.others_inside(p);
        let channel = self
            .activity
            .session
            .as_ref()
            .map_or("", |s| s.channel.as_str());
        let mut names = vec![
            card.name.as_str(),
            swap.entry.name.as_str(),
            p.channel.as_str(),
            channel,
        ];
        names.extend(others.iter().map(String::as_str));
        let title = masked(card.title.join(" "), &names);
        let about = masked(format!("{} {}", card.detail.join(" "), card.inside), &names);
        let question = holder(tree, At::Question, card.rect, Role::AlertDialog, &title);
        question.set_description(about);
        question.set_modal();
        for (c, r, label) in [
            (swap::Choice::Cancel, card.cancel, web!("common.cancel")),
            (swap::Choice::Confirm, card.confirm, web!("activities.swap")),
        ] {
            stop(tree, At::Swap(c), r, Role::Button, label, swap.focus == c);
        }
    }
    /// Moves the keyboard to a target of the picker and scrolls it in.
    pub(in crate::chat_ops::activities) fn focus_picker(&mut self, t: Target) -> bool {
        let open = self
            .activity
            .picker
            .as_ref()
            .is_some_and(|p| p.swap.is_none());
        if !self.picker_shown() || !open {
            return false;
        }
        let layout = self.picker_layout();
        if !layout.targets().iter().any(|(k, _)| *k == t) {
            return false;
        }
        let p = self.activity.picker.as_mut().unwrap();
        p.focus = Some(t);
        reveal(p, &layout);
        true
    }
}
