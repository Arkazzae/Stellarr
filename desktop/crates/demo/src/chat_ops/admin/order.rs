use super::*;
use stellarr_client::chat_ops::admin::order::{Change, Layout, Target};

#[derive(Clone)]
pub(crate) enum Step {
    List(Arc<Layout>),
    Room(Arc<Layout>, usize),
    Confirm(Change),
}
fn local(label: impl Into<String>, step: Step) -> Choice {
    (label.into(), Pick::Order(Box::new(step)))
}
fn group(layout: &Layout, key: &Option<String>) -> String {
    match key {
        None => web!("srv.audit.v.noSection").into(),
        Some(id) => layout
            .sections
            .iter()
            .find(|s| &s.id == id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| {
                tr!("Sekcja ukryta", "Hidden section", "Verborgener Bereich").into()
            }),
    }
}
pub(crate) fn show(t: &mut Tools, step: Step, w: u32) {
    let mut items = vec![];
    match step {
        Step::List(layout) => {
            items.push(request(
                tr!(
                    "Wróć do ustawień",
                    "Back to settings",
                    "Zurück zu Einstellungen"
                ),
                Request::Menu,
            ));
            for (i, r) in layout.rooms.iter().enumerate() {
                items.push(local(
                    format!("{} · {}", r.name, group(&layout, &r.section_id)),
                    Step::Room(layout.clone(), i),
                ));
            }
            t.show(
                tr!(
                    "Kolejność i sekcje",
                    "Order and sections",
                    "Reihenfolge und Bereiche"
                ),
                "",
                items,
            )
        }
        Step::Room(layout, i) => {
            let Some(r) = layout.rooms.get(i) else { return };
            let change = |target| Change {
                seen: layout.clone(),
                index: i,
                target,
            };
            items.push(local(
                tr!("Wróć do listy", "Back to list", "Zurück zur Liste"),
                Step::List(layout.clone()),
            ));
            bots::info(
                &mut items,
                &format!("{} · {}", r.name, group(&layout, &r.section_id)),
                w,
            );
            for (up, label, target) in [
                (
                    true,
                    tr!("Przenieś nad", "Move above", "Darüber verschieben"),
                    Target::Up,
                ),
                (
                    false,
                    tr!("Przenieś pod", "Move below", "Darunter verschieben"),
                    Target::Down,
                ),
            ] {
                if let Some(other) = layout.neighbor(i, up) {
                    items.push(request(
                        format!("{label} · {}", layout.rooms[other].name),
                        Request::Order(Some(change(target))),
                    ));
                }
            }
            for key in
                std::iter::once(None).chain(layout.sections.iter().map(|s| Some(s.id.clone())))
            {
                if key != r.section_id {
                    items.push(local(
                        tr_fmt!(
                            "Przenieś do… · {}",
                            "Move to… · {}",
                            "Verschieben nach… · {}",
                            group(&layout, &key)
                        ),
                        Step::Confirm(change(Target::Section(key))),
                    ));
                }
            }
            t.show(
                tr!("Położenie kanału", "Channel position", "Kanalposition"),
                "",
                items,
            )
        }
        Step::Confirm(change) => {
            let Target::Section(dest) = &change.target else {
                return;
            };
            let Some(r) = change.seen.rooms.get(change.index) else {
                return;
            };
            items.push(local(
                web!("friends.cancel"),
                Step::Room(change.seen.clone(), change.index),
            ));
            bots::info(
                &mut items,
                &tr_fmt!(
                    "Kanał {} · {} → {}. Zmiana sekcji może zmienić dostęp członków do kanału.",
                    "Channel {} · {} → {}. Changing section may change who can access the channel.",
                    "Kanal {} · {} → {}. Der Bereichswechsel kann den Zugriff auf den Kanal ändern.",
                    r.name,
                    group(&change.seen, &r.section_id),
                    group(&change.seen, dest)
                ),
                w,
            );
            items.push(request(
                tr!(
                    "Przenieś na koniec grupy",
                    "Move to end of group",
                    "Ans Gruppenende verschieben"
                ),
                Request::Order(Some(change)),
            ));
            t.show(
                tr!("Przenieść kanał?", "Move channel?", "Kanal verschieben?"),
                "",
                items,
            )
        }
    }
}
