//! The panel for a screen reader, named and said as the web's `GifBrowser`.
//! Every GIF is in the tree, also one scrolled out of view: moving to it
//! scrolls it in, as Tab does.
use super::*;
use crate::accessibility::live::Line;
use crate::accessibility::typed::Wrap;
use crate::accessibility::{Snapshot, Target as Access};
use accesskit::{Action as Request, Live, Node, Role};

/// A place in the panel, as the tree holds it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stop(Target);

/// What the source is called where the web names it; GIPHY has words of its
/// own.
fn named(provider: &Provider) -> Option<&str> {
    let custom = provider.template.is_some();
    custom.then_some(provider.name.as_str())
}
/// The field's name, which is its hint too.
pub(super) fn search_name(provider: &Provider) -> String {
    match named(provider) {
        Some(name) => tr_fmt!(
            "Szukaj w serwisie {name}",
            "Search {name}",
            "In {name} suchen"
        ),
        None => web!("gif.search").to_owned(),
    }
}
fn tile_name(provider: &Provider, item: &Item) -> String {
    let untitled;
    // Not every source gives its GIFs words.
    let alt = if !item.alt.is_empty() {
        item.alt.as_str()
    } else if let Some(name) = named(provider) {
        untitled = tr_fmt!("GIF z serwisu {name}", "GIF from {name}", "GIF von {name}");
        &untitled
    } else {
        web!("gif.untitled")
    };
    tr_fmt!("Wyślij GIF: {alt}", "Send GIF: {alt}", "GIF senden: {alt}")
}

impl Picker {
    /// The words over the results.
    pub(super) fn title(&self) -> String {
        let term = self.query.body.trim();
        if term.is_empty() {
            return web!("gif.popular").into();
        }
        tr_fmt!(
            "Wyniki dla „{term}”",
            "Results for “{term}”",
            "Ergebnisse für “ {term} ”"
        )
    }
}

impl ChatScene {
    pub(crate) fn accessible_gifs(&self, tree: &mut Snapshot) {
        let b = &self.gifs;
        let (Some(p), Some(provider)) = (&b.picker, &b.provider) else {
            return;
        };
        let g = self.gif_grid();
        // While one is on its way nothing takes a press.
        let busy = b.sending.is_some();
        let say = |tree: &mut Snapshot, r: Rect, words: &str| {
            let mut node = Node::new(Role::Label);
            node.set_value(words);
            tree.plain(Access::Read, r, node);
        };
        let stop = |tree: &mut Snapshot, t: Target, r: Rect, role: Role, name: &str| {
            let node = tree.control(Access::Gif(Stop(t)), r, role, name, p.focus == t);
            if role == Role::Link {
                node.add_action(Request::Click);
            }
            if busy && role != Role::Link {
                node.set_disabled();
            }
        };
        let mut panel = Node::new(Role::Dialog);
        panel.set_label(web!("gif.browser"));
        tree.plain(Access::Read, g.panel, panel);
        tree.enter();
        let name = search_name(provider);
        stop(tree, Target::Search, g.input, Role::SearchInput, &name);
        tree.typed(&p.query, Wrap::One);
        let close = web!("gif.close");
        stop(tree, Target::Close, g.close, Role::Button, close);
        let head = Rect::new(g.input.x, g.area.y - 27, g.area.width, 19);
        say(tree, head, &p.title());
        if self.geometry.w >= 480 {
            say(tree, head, web!("gif.sendImmediately"));
        }
        if p.waiting() {
            let mut node = Node::new(Role::Group);
            node.set_label(web!("gif.loading"));
            node.set_busy();
            tree.plain(Access::Read, g.area, node);
        } else if p.items.is_empty() && !p.failed {
            say(tree, g.area, web!("gif.noResults"));
            say(tree, g.area, web!("gif.noResultsDetail"));
        }
        for (i, item) in p.items.iter().enumerate() {
            let r = g.tile(i, p);
            // One out of view keeps its own box.
            let r = r.intersection(g.area).unwrap_or(r);
            let name = tile_name(provider, item);
            stop(tree, Target::Tile(i), r, Role::Button, &name);
        }
        if p.failed {
            tree.live(Line::Gifs, web!("gif.fetchFailed"), Live::Assertive);
            let r = g.again(p);
            let r = r.intersection(g.area).unwrap_or(r);
            stop(tree, Target::Again, r, Role::Button, web!("gif.retry"));
        }
        if p.send_error {
            tree.live(Line::GifUnsent, web!("gif.sendFailed"), Live::Assertive);
        }
        let credit = if named(provider).is_some() {
            provider.credit.as_str()
        } else {
            web!("gif.poweredBy")
        };
        if provider.attribution.is_some() {
            stop(tree, Target::Credit, g.credit, Role::Link, credit);
        } else {
            say(tree, g.credit, credit);
        }
    }
    /// A reader moved the focus to a place in the panel.
    pub(crate) fn focus_gif(&mut self, Stop(t): Stop) -> bool {
        if self.gifs.sending.is_some() {
            return false;
        }
        let g = self.gif_grid();
        let b = &mut self.gifs;
        let (Some(p), Some(provider)) = (&mut b.picker, &b.provider) else {
            return false;
        };
        let there = match t {
            Target::Search | Target::Close => true,
            Target::Tile(i) => i < p.items.len(),
            Target::Again => p.failed,
            Target::Credit => provider.attribution.is_some(),
        };
        if there {
            p.focus = t;
            p.ring = true;
            g.reveal(p);
        }
        there
    }
}
