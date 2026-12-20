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
        None => "Bez sekcji".into(),
        Some(id) => layout
            .sections
            .iter()
            .find(|s| &s.id == id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "Sekcja ukryta".into()),
    }
}
pub(crate) fn show(t: &mut Tools, step: Step, w: u32) {
    let mut items = vec![];
    match step {
        Step::List(layout) => {
            items.push(request("Wróć do ustawień", Request::Menu));
            for (i, r) in layout.rooms.iter().enumerate() {
                items.push(local(
                    format!("{} · {}", r.name, group(&layout, &r.section_id)),
                    Step::Room(layout.clone(), i),
                ));
            }
            t.show("Kolejność i sekcje", "", items)
        }
        Step::Room(layout, i) => {
            let Some(r) = layout.rooms.get(i) else { return };
            let change = |target| Change {
                seen: layout.clone(),
                index: i,
                target,
            };
            items.push(local("Wróć do listy", Step::List(layout.clone())));
            bots::info(
                &mut items,
                &format!("{} · {}", r.name, group(&layout, &r.section_id)),
                w,
            );
            for (up, label, target) in [
                (true, "Przenieś nad", Target::Up),
                (false, "Przenieś pod", Target::Down),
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
                        format!("Przenieś do… · {}", group(&layout, &key)),
                        Step::Confirm(change(Target::Section(key))),
                    ));
                }
            }
            t.show("Położenie kanału", "", items)
        }
        Step::Confirm(change) => {
            let Target::Section(dest) = &change.target else {
                return;
            };
            let Some(r) = change.seen.rooms.get(change.index) else {
                return;
            };
            items.push(local(
                "Anuluj",
                Step::Room(change.seen.clone(), change.index),
            ));
            bots::info(
                &mut items,
                &format!(
                    "Kanał {} · {} → {}. Zmiana sekcji może zmienić dostęp członków do kanału.",
                    r.name,
                    group(&change.seen, &r.section_id),
                    group(&change.seen, dest)
                ),
                w,
            );
            items.push(request(
                "Przenieś na koniec grupy",
                Request::Order(Some(change)),
            ));
            t.show("Przenieść kanał?", "", items)
        }
    }
}
