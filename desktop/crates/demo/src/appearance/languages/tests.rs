//! The translation of messages on the page of languages.
use super::super::tests::scene;
use super::translation::Tone;
use super::*;
use crate::accessibility::Snapshot;
use crate::translation::tests::{turn_on, turn_on_watched};
use accesskit::Role;
use stellarr_client::translation::{Choice, Language, Model, Update};

const ON: Choice = Choice {
    on: true,
    into: Language::English,
};

fn page(w: u32, h: u32) -> ChatScene {
    let mut c = scene(w, h);
    c.activate_setting(Target::Nav(Page::Language));
    c
}
fn knobs(c: &ChatScene) -> Vec<Knob> {
    let items = c.settings_layout().items.into_iter();
    let knob = |item: Item| match item.target {
        Target::Translation(knob) => Some(knob),
        _ => None,
    };
    items.filter_map(knob).collect()
}
fn parts(c: &ChatScene) -> Vec<Part> {
    let decor = c.settings_layout().decor.into_iter();
    let part = |d: Decor| match d {
        Decor::Translation(_, part) => Some(part),
        _ => None,
    };
    decor.filter_map(part).collect()
}
fn says(c: &ChatScene, words: &str) -> bool {
    let decor = c.settings_layout().decor;
    let mut text = decor.iter().filter_map(|d| match d {
        Decor::Text(.., text, _, _) => Some(text),
        _ => None,
    });
    text.any(|text| text.contains(words))
}
fn press(c: &mut ChatScene, knob: Knob) {
    let l = c.settings_layout();
    let is = |item: &&Item| item.target == Target::Translation(knob);
    let r = l.items.iter().find(is).expect("the control").rect;
    c.appearance.scroll = l.bring(r);
    let l = c.settings_layout();
    let r = l.items.iter().find(is).unwrap().rect;
    for e in [Event::Move(r.x + 6, r.y + 12), Event::Down, Event::Up] {
        c.event(e, 0);
    }
}

#[test]
fn turning_translation_on_brings_its_settings_and_its_model() {
    let mut c = page(1280, 800);
    turn_on(&mut c, Choice::default(), false);
    assert_eq!(knobs(&c), [Knob::On]);
    press(&mut c, Knob::On);
    let action = c.take_action();
    assert!(matches!(action, Some(Action::Translation(ON, false))));
    let all = [
        Knob::On,
        Knob::Into(Language::English),
        Knob::Into(Language::Polish),
        Knob::Alone,
    ];
    assert_eq!(knobs(&c), all);
    c.translation_update(Update::Model(Model::Missing(37)));
    assert!(says(&c, "37 MB"));
    // Until the model is here nothing is translated by itself.
    press(&mut c, Knob::Alone);
    assert!(c.take_action().is_none() && !c.translation_stop(Knob::Alone));
    c.translation_update(Update::Model(Model::Fetching(40)));
    assert!(says(&c, "40%") && parts(&c).contains(&Part::Bar(40)));
    c.translation_update(Update::Model(Model::Ready));
    assert!(parts(&c).contains(&Part::Sign(Tone::Good, "tick")));
    press(&mut c, Knob::Alone);
    let action = c.take_action();
    let alone = Action::TranslateByItself(true, Language::English);
    assert!(matches!(action, Some(a) if a == alone));
    press(&mut c, Knob::On);
    let off = Choice { on: false, ..ON };
    let action = c.take_action();
    assert!(matches!(action, Some(Action::Translation(choice, _)) if choice == off));
    assert_eq!(knobs(&c), [Knob::On]);
}
#[test]
fn a_model_that_did_not_come_is_asked_for_once_more_and_no_oftener() {
    let mut c = page(1280, 800);
    let wish = turn_on_watched(&mut c, ON, false);
    c.translation_update(Update::Model(Model::Failed));
    assert_eq!(knobs(&c).last(), Some(&Knob::Again));
    for _ in 0..3 {
        c.tick_translations();
    }
    let before = format!("{:?}", wish());
    press(&mut c, Knob::Again);
    assert_ne!(format!("{:?}", wish()), before);
    // A server without the model has no more to give.
    c.translation_update(Update::Model(Model::Unavailable));
    assert_eq!(knobs(&c).last(), Some(&Knob::Alone));
    assert!(says(&c, web!("language.model.unavailable")));
}
#[test]
fn the_arrows_choose_the_language_and_tab_stops_once() {
    let mut c = page(1280, 800);
    turn_on(&mut c, ON, true);
    assert!(c.translations.automatic());
    c.appearance.focus = Some(Target::Translation(Knob::On));
    c.event(Event::Tab { reverse: false }, 0);
    let english = Target::Translation(Knob::Into(Language::English));
    assert_eq!(c.appearance.focus, Some(english));
    c.event(Event::Key(Key::Right), 0);
    let polish = Target::Translation(Knob::Into(Language::Polish));
    assert_eq!(c.appearance.focus, Some(polish));
    let into = Choice {
        into: Language::Polish,
        ..ON
    };
    let action = c.take_action();
    assert!(matches!(action, Some(Action::Translation(choice, false)) if choice == into));
    // The other model is not here yet, so the switch is passed over.
    c.event(Event::Tab { reverse: false }, 0);
    assert_ne!(c.appearance.focus, Some(Target::Translation(Knob::Alone)));
}
#[test]
fn the_group_holds_all_it_has_in_every_window() {
    let models = [
        Model::Checking,
        Model::Missing(37),
        Model::Fetching(100),
        Model::Ready,
        Model::Unavailable,
        Model::Failed,
    ];
    for locale in ROWS {
        for (w, h) in [(320, 660), (480, 700), (696, 450), (900, 700), (1280, 800)] {
            for model in models {
                let mut c = page(w, h);
                c.pick_locale(locale);
                turn_on(&mut c, ON, false);
                c.translation_update(Update::Model(model));
                let l = c.settings_layout();
                let mut groups = l.decor.iter().enumerate().filter_map(|(i, d)| match d {
                    Decor::Group(r) => Some((i, *r)),
                    _ => None,
                });
                let (from, group) = groups.nth(1).expect("the second box");
                let name = format!("{locale:?} {w} {model:?}");
                let within = |r: Rect| r.intersection(group) == Some(r);
                for d in &l.decor[from..] {
                    let r = match d {
                        Decor::Text(x, y, _, text, face, _) => {
                            let y = y.top(face.size(), 1.);
                            Rect::new(*x, y, face.width(text), face.size())
                        }
                        Decor::Translation(r, _) => *r,
                        _ => continue,
                    };
                    assert!(within(r), "{name}: {r:?} in {group:?}");
                }
                for item in &l.items {
                    if matches!(item.target, Target::Translation(_)) {
                        let r = item.rect;
                        let r = Rect::new(r.x, r.y + l.offset, r.width, r.height);
                        assert!(within(r), "{name}: {:?}", item.target);
                    }
                }
            }
        }
    }
}
#[test]
fn a_reader_hears_what_the_model_does() {
    let mut c = page(1280, 800);
    turn_on(&mut c, ON, false);
    c.translation_update(Update::Model(Model::Fetching(5)));
    let tree = Snapshot::new(1., None, Some(&c));
    // The app's own language has choices of these names too, over this group.
    let find = |role: Role, name: &str| {
        let mut nodes = tree.items.iter().rev().map(|item| &item.node);
        nodes.find(|node| node.role() == role && node.label() == Some(name))
    };
    let alone = find(Role::Switch, web!("language.translation.auto"));
    assert!(alone.expect("the switch").is_disabled());
    assert!(find(Role::RadioGroup, web!("language.translation.targetLabel")).is_some());
    let english = find(Role::RadioButton, Locale::En.name()).expect("a choice");
    assert_eq!(english.toggled(), Some(accesskit::Toggled::True));
    assert!(find(Role::Status, web!("language.model.downloading")).is_some());
}
