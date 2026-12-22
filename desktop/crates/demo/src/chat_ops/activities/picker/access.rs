//! The picker and the swap question for a screen reader. Every card is in
//! the tree, also one scrolled out of view: moving to it scrolls it in, as
//! Tab does.
use super::super::access::{At, Lines, holder, status, stop};
use super::layout::{Pill, full_face};
use super::*;
use crate::accessibility::Snapshot;
use crate::accessibility::typed::Wrap;
use accesskit::{Live, Role, Toggled};

impl ChatScene {
    pub(in crate::chat_ops::activities) fn accessible_picker(&self, tree: &mut Snapshot) {
        if let Some(card) = self.swap_card() {
            return self.accessible_swap(tree, card);
        }
        let p = self.activity.picker.as_deref().unwrap();
        let l = self.picker_layout();
        let place = if p.voice() {
            tr_fmt!("Na kanale {}", "On {}", "Auf {}", p.channel)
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
        if let Some(b) = &l.content.banner {
            // The seconds would be read out one by one.
            let words = match &p.failure {
                Some(f) if b.retry.is_some() && f.status != 0 => {
                    let error = tr_fmt!("Błąd {}.", "Error {}.", "Fehler {}.", f.status);
                    format!("{}. {error}", web!("activities.serverDown"))
                }
                Some(_) if b.retry.is_some() => web!("activities.serverDown").to_owned(),
                _ => format!("{} {}", b.title.join(" "), b.detail.join(" ")),
            };
            status(tree, At::Status, b.rect, &words, Live::Polite);
        }
        if let Some(t) = &l.content.top {
            let detail = t.detail.join(" ");
            let mut words: Vec<&str> = t.caption.iter().map(|(_, c)| *c).collect();
            words.extend([t.name.as_str(), detail.as_str()]);
            words.extend(t.note.iter().map(|(n, ..)| n.as_str()));
            lines.say(tree, t.row, &words.join(", "));
        }
        if let Some(r) = l.content.skeleton.first() {
            status(tree, At::Notice, *r, web!("common.loading"), Live::Polite);
        }
        if let (Some(e), Some(library)) = (&l.content.empty, &p.library) {
            let (title, detail) = layout::empty_words(p, library);
            let mut words = format!("{title}. {detail}");
            if let Some(owner) = library.owner.as_ref().filter(|_| e.owner.is_some()) {
                let who = web!("activities.owner");
                words = format!("{words} {who}: {}", owner.name);
            }
            lines.say(tree, e.rect, &words);
        }
        if let Some(m) = &l.content.missing {
            let query = p.query.body.trim();
            let words = tr_fmt!(
                "Nic nie pasuje do „{}”.",
                "Nothing matches “{}”.",
                "Keine Treffer für „{}“.",
                query
            );
            status(tree, At::Notice, m.rect, &words, Live::Polite);
        }
        for (t, r) in targets.iter().filter(|(t, _)| !head(t)) {
            self.picker_stop(tree, p, &l, *t, *r);
        }
        if let (Some((r, _)), Some(library)) = (&l.content.note, &p.library) {
            lines.say(tree, *r, &voice_only(&library.voice_only));
        }
    }
    fn picker_stop(&self, tree: &mut Snapshot, p: &Picker, l: &Layout, t: Target, r: Rect) {
        // One out of view keeps its own box; moving to it scrolls it in.
        let r = l.seen(t, r).unwrap_or(r);
        let top = l.content.top.as_ref().map_or("", |t| t.name.as_str());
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
            Target::Write => web!("activities.message").to_owned(),
            Target::Cockpit => web!("activities.openCockpit").to_owned(),
            Target::Card(i) => {
                let Some(e) = entry(i) else { return };
                format!("{}, {}", e.name, self.card_action(p, e))
            }
            Target::Solo(i) => {
                let Some(e) = entry(i) else { return };
                solo_start(&e.name)
            }
        };
        let role = match t {
            Target::Search => Role::SearchInput,
            Target::Cockpit => Role::Link,
            _ => Role::Button,
        };
        let node = stop(tree, At::Picker(t), r, role, &label, p.focus == Some(t));
        match t {
            Target::Group(i) => node.set_toggled(Toggled::from(i == p.group)),
            Target::Card(i) => {
                let Some(e) = entry(i) else { return };
                let mut about = e.summary().to_owned();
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
        if t == Target::Search {
            tree.typed(&p.query, Wrap::One);
        }
    }
    /// The web's `title` under the pointer: a card says what a press does or
    /// why it cannot, its Solo pill and "Full" say more than they show.
    pub(in crate::chat_ops::activities) fn picker_hint(
        &self,
        (x, y): (i32, i32),
    ) -> Option<(Rect, String)> {
        let p = self.activity.picker.as_deref()?;
        if p.swap.is_some() || p.grip.is_some() {
            return None;
        }
        let l = self.picker_layout();
        let card = |i: usize| l.content.cards.iter().find(|c| c.index == i);
        match l.hit((x, y)) {
            Some(Target::Card(i)) => {
                let words = self.card_action(p, p.entries().get(i)?);
                Some((card(i)?.head, words))
            }
            Some(Target::Solo(i)) => {
                let pills = &card(i)?.pills;
                let (_, r, _) = pills.iter().find(|(pill, ..)| *pill == Pill::Solo)?;
                Some((*r, solo_start(&p.entries().get(i)?.name)))
            }
            None => {
                let (words, left, top) = l.content.top.as_ref()?.note.as_ref()?;
                let r = Rect::new(*left, *top, full_face().width(words), 20);
                let live = p.library.as_ref()?.live.as_ref()?;
                let full = words == web!("activities.full");
                (full && r.contains(x, y) && l.body.contains(x, y)).then(|| {
                    let words = tr_fmt!(
                        "Komplet, {} z {}. Spróbuj, gdy ktoś wyjdzie.",
                        "Full, {} of {}. Try again when someone leaves.",
                        "Voll, {} von {}. Versuchen Sie es erneut, wenn jemand geht.",
                        live.participants.len(),
                        live.seats.unwrap_or(0)
                    );
                    (r, words)
                })
            }
            _ => None,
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
                p.channel
            )
        } else {
            web!("activities.launchSolo").to_owned()
        }
    }
    fn accessible_swap(&self, tree: &mut Snapshot, card: question::Card) {
        let p = self.activity.picker.as_deref().unwrap();
        let Some(swap) = &p.swap else { return };
        let title = card.title.join(" ");
        let about = format!("{} {}", card.detail.join(" "), card.words.line);
        let question = holder(tree, At::Question, card.rect, Role::AlertDialog, &title);
        question.set_description(about);
        question.set_modal();
        for (c, r, label) in card.answers() {
            let focused = swap.answer.focus == c;
            stop(tree, At::Swap(c), r, Role::Button, label, focused);
        }
    }
    /// Moves the keyboard to a target of the picker and scrolls it in.
    pub(in crate::chat_ops::activities) fn focus_picker(&mut self, t: Target) -> bool {
        let open = self
            .activity
            .picker
            .as_deref()
            .is_some_and(|p| p.swap.is_none());
        if !self.picker_shown() || !open {
            return false;
        }
        let layout = self.picker_layout();
        if !layout.targets().iter().any(|(k, _)| *k == t) {
            return false;
        }
        let p = self.activity.picker.as_deref_mut().unwrap();
        p.focus = Some(t);
        reveal(p, &layout);
        true
    }
}
/// The Solo pill's name, which its label says for short.
fn solo_start(name: &str) -> String {
    tr_fmt!(
        "Uruchom {} solo, w oknie",
        "Play {} on your own, in a window",
        "{} allein spielen, im Fenster",
        name
    )
}
