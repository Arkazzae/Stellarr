//! The event form for a screen reader, as the web's `EventSheet`: every
//! field by its label and what is typed or chosen in it, with the hints and
//! what the server refused where they stand. The open month is read alone.
use super::*;
use crate::accessibility::groups::Groups;
use crate::accessibility::live::Line;
use crate::accessibility::typed::Wrap;
use crate::accessibility::{Snapshot, Target as Access};
use accesskit::{Action as Request, HasPopup, Invalid, Live, Node, Role, Toggled};
use inbox::say;

/// A place in the form, as the tree holds it, or a day of the open month.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Stop(Field, Option<Date>);

/// A label with the web's "opcjonalnie" after it.
fn optional(name: &str) -> String {
    format!("{name} {}", web!("composer.event.optional"))
}

impl EventSheet {
    /// What a field is, what it is called and the group it belongs to.
    fn told(&self, t: &Tools, field: Field) -> (Role, String, Option<&'static str>) {
        let place = Some(web!("composer.event.where"));
        let time = Some(web!("composer.event.when"));
        let seats = Some(web!("composer.event.seats"));
        let (role, name, group) = match field {
            Field::Name => (Role::TextInput, web!("composer.event.name"), None),
            Field::Kind(voice) => {
                let (kind, detail) = kind_words(voice);
                return (Role::Button, format!("{kind} {detail}"), place);
            }
            Field::Channel => (Role::ComboBox, web!("composer.event.channel"), place),
            Field::Place => (Role::TextInput, web!("composer.event.place"), place),
            Field::Day => {
                let day = day_label(self.calendar.day);
                let name = format!("{}: {day}", web!("composer.event.date"));
                return (Role::Button, name, time);
            }
            Field::Start => (Role::TextInput, web!("composer.event.start"), time),
            Field::End => (Role::TextInput, web!("composer.event.end"), time),
            Field::About => {
                let name = optional(web!("composer.event.description"));
                return (Role::MultilineTextInput, name, None);
            }
            Field::Limited(false) => (Role::Button, web!("composer.event.noLimit"), seats),
            Field::Limited(true) => (Role::Button, web!("composer.event.limit"), seats),
            Field::Count => (Role::TextInput, web!("composer.event.seatCount"), seats),
            Field::Repeat(i) => {
                let group = Some(web!("composer.event.repeat"));
                (Role::Button, repeat_label(i), group)
            }
            Field::Announce => {
                let name = optional(web!("composer.event.announce"));
                return (Role::ComboBox, name, None);
            }
            Field::Cancel => (Role::Button, web!("common.cancel"), None),
            Field::Save => {
                let name = t.choices.first().map_or("", |(name, _)| name);
                (Role::Button, name, None)
            }
            Field::Calendar(Part::Prev) => {
                (Role::Button, web!("composer.schedule.previousMonth"), None)
            }
            Field::Calendar(Part::Next) => {
                (Role::Button, web!("composer.schedule.nextMonth"), None)
            }
            Field::Calendar(_) | Field::Month => {
                return (Role::Button, self.calendar.day_name(), None);
            }
        };
        (role, name.to_owned(), group)
    }
    /// What stands under a field: its hint, and what the server would not
    /// take of it.
    fn under(&self, field: Field) -> Vec<String> {
        let (hint, said): (String, &[Said]) = match field {
            Field::Name => (String::new(), &[Said::Name]),
            Field::Kind(false) if self.voice && self.voices.is_empty() => (
                web!("composer.event.noVoiceChannels").into(),
                &[Said::Place],
            ),
            Field::Channel | Field::Place => (String::new(), &[Said::Place]),
            Field::End => (self.hint().0, &[Said::Start, Said::End]),
            Field::About => (String::new(), &[Said::Text]),
            Field::Limited(true) if !self.limited => (String::new(), &[Said::Seats]),
            Field::Count => {
                let unit = web!("composer.event.seatsUnit");
                let hint = format!("{unit}\n{}", web!("composer.event.seatsHint"));
                (hint, &[Said::Seats])
            }
            Field::Announce => (String::new(), &[Said::Announce]),
            _ => return vec![],
        };
        let said = said.iter().filter(|said| self.refused.contains(said));
        let said = said.map(|said| said.words().to_owned());
        let hint = Some(hint).filter(|hint| !hint.is_empty());
        hint.into_iter().chain(said).collect()
    }
}

impl ChatScene {
    /// False while the form is not open.
    pub(in crate::chat_ops) fn accessible_event_form(&self, tree: &mut Snapshot) -> bool {
        let t = &self.tools;
        let sheet = t.agenda.as_deref().and_then(|a| a.event.as_deref());
        let (Some(sheet), Some(l)) = (sheet, self.event_layout()) else {
            return false;
        };
        let mut groups = Groups::default();
        let mut stop = |tree: &mut Snapshot, field: Field, r: Rect| {
            let (role, name, group) = sheet.told(t, field);
            groups.turn(tree, group.map(|name| (Role::Group, name)));
            groups.hold(tree, r);
            let focused = sheet.focus == field;
            let at = Access::EventForm(Stop(field, None));
            let node = tree.control(at, r, role, &name, focused);
            if role == Role::ComboBox {
                node.add_action(Request::Click);
                let open = sheet.list.is_open() && sheet.listing == Some(field);
                // The arrows move through the open list; its row is the value.
                let (names, chosen) = sheet.offers(field).unwrap_or_default();
                let row = if open { Some(sheet.list.lit()) } else { chosen };
                node.set_value(row.and_then(|i| names.get(i)).map_or("—", String::as_str));
                node.set_expanded(open);
            }
            match field {
                Field::Kind(voice) => node.set_toggled(Toggled::from(sheet.voice == voice)),
                Field::Limited(on) => node.set_toggled(Toggled::from(sheet.limited == on)),
                Field::Repeat(i) => node.set_toggled(Toggled::from(sheet.repeat == i)),
                Field::Day => {
                    node.set_has_popup(HasPopup::Dialog);
                    node.set_expanded(sheet.open);
                }
                Field::Count if sheet.seats().is_none() => node.set_invalid(Invalid::True),
                Field::Save if !sheet.ready() || t.busy => node.set_disabled(),
                Field::Calendar(part) if !sheet.calendar.can(part) => node.set_disabled(),
                _ => {}
            }
            if let Some(draft) = sheet.draft(field) {
                let wrap = match field {
                    Field::About => (self.event_about())
                        .map_or(Wrap::Paragraphs, |(r, hand, ..)| Wrap::Message(r, hand)),
                    _ => Wrap::One,
                };
                tree.typed(draft, wrap);
            }
        };
        let mut card = Node::new(Role::Dialog);
        card.set_modal();
        if let Some(area) = l.calendar {
            card.set_label(sheet.calendar.month());
            tree.plain(Access::Month, area, card);
            tree.enter();
            for (part, r) in sheet.calendar.parts(area.into()) {
                match part {
                    Part::Prev | Part::Next => stop(tree, Field::Calendar(part), r),
                    Part::Grid => {
                        let at = |day| Access::EventForm(Stop(CALENDAR, day));
                        let focused = sheet.focus == CALENDAR;
                        sheet.calendar.read_days(tree, area.into(), focused, at);
                    }
                    Part::Time => {}
                }
            }
            return true;
        }
        card.set_label(t.title.as_str());
        tree.plain(Access::Read, l.paper.card, card);
        tree.enter();
        // One out of view keeps its own box.
        let seen = |r: Rect| r.intersection(l.paper.view).unwrap_or(r);
        if let Some(server) = self.shell.servers.get(self.shell.server) {
            let words = tr_fmt!("Na serwerze {server}", "On {server}", "Auf {server}");
            say(tree, l.paper.card, words);
        }
        for &(field, r) in &l.paper.parts {
            stop(tree, field, seen(r));
            for words in sheet.under(field) {
                say(tree, seen(r), words);
            }
        }
        if !t.busy && !t.error.is_empty() {
            tree.live(Line::Refused, t.error.as_str(), Live::Assertive);
        }
        true
    }
    /// A reader moved the focus to a place in the form.
    pub(crate) fn focus_event_form(&mut self, Stop(field, day): Stop) -> bool {
        if let Some(day) = day {
            let sheet = self.event_sheet_mut().filter(|sheet| sheet.open);
            if !sheet.is_some_and(|sheet| sheet.calendar.choose(day)) {
                return false;
            }
        }
        let ready = self.event_sheet().is_some_and(EventSheet::ready) && !self.tools.busy;
        let layout = self.event_layout();
        let there = layout.is_some_and(|l| l.order().contains(&field));
        let there = there && (field != Field::Save || ready);
        if there {
            if let Some(sheet) = self.event_sheet_mut().filter(|s| s.listing != Some(field)) {
                sheet.list.close();
                sheet.listing = None;
            }
            self.focus_event(field, false);
        }
        there
    }
}
