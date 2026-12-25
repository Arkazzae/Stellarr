use accesskit::{
    Action, ActionRequest, Live, Node, NodeId, Role, TextPosition, TextSelection, TreeId, TreeInfo,
    TreeUpdate,
};
use accesskit_winit::WindowEvent;
use std::time::{Duration, Instant};
use stellarr_demo::{
    accessibility::{Item, Snapshot},
    language,
};

const ROOT: NodeId = NodeId(0);
/// How long at least a node that tells of new messages stays in the tree.
/// Windows hands a reader the node and lets it ask for the words later.
const TOLD: Duration = Duration::from_secs(3);

#[derive(Default)]
pub(super) struct Bridge {
    active: bool,
    serial: u64,
    last: Option<Published>,
    /// The window's name, when it is not the app's.
    label: Option<String>,
}

struct Published {
    snapshot: Snapshot,
    ids: Vec<NodeId>,
    /// The items that stand in each item, and those in none.
    held: Vec<Vec<NodeId>>,
    top: Vec<NodeId>,
    /// The lines of what is typed in each item, for the ones that have any.
    runs: Vec<Vec<NodeId>>,
    /// The nodes that tell of new messages, after the snapshot's own.
    told: Vec<(NodeId, Instant)>,
    language: &'static str,
    label: Option<String>,
}

impl Bridge {
    /// Names the window to readers, as its title does.
    pub fn label(&mut self, label: Option<String>) {
        self.label = label;
    }

    pub fn event(&mut self, event: WindowEvent) -> Option<ActionRequest> {
        match event {
            WindowEvent::InitialTreeRequested => self.active = true,
            WindowEvent::AccessibilityDeactivated => self.active = false,
            WindowEvent::ActionRequested(request) => return self.active.then_some(request),
        }
        // Never reuse an action target after deactivation or a fresh tree request.
        self.last = None;
        None
    }

    pub fn resolve(&self, request: &ActionRequest, current: &Snapshot) -> Option<&Item> {
        let last = self.last.as_ref()?;
        if request.target_tree != TreeId::ROOT
            || request.data.is_some()
            || !matches!(request.action, Action::Focus | Action::Click)
            || last.snapshot != *current
        {
            return None;
        }
        let i = last.ids.iter().position(|&id| id == request.target_node)?;
        let item = &last.snapshot.items[i];
        item.node.supports_action(request.action).then_some(item)
    }

    pub fn update(&mut self, build: impl FnOnce() -> Snapshot) -> Option<TreeUpdate> {
        if !self.active {
            return None;
        }
        let snapshot = build();
        let language = language::current().code();
        let old = self.last.as_ref();
        if old.is_some_and(|p| {
            p.snapshot == snapshot && p.language == language && p.label == self.label
        }) {
            return None;
        }
        let mut focus = ROOT;
        let mut nodes = Vec::new();
        let mut ids = Vec::with_capacity(snapshot.items.len());
        let mut runs = Vec::with_capacity(snapshot.items.len());
        let mut kept = Vec::with_capacity(snapshot.items.len());
        // Two items may be alike, but no two of them are one node.
        let mut taken = vec![false; old.map_or(0, |p| p.ids.len())];
        // The snapshot is bounded by the viewport, independent of history size.
        for item in &snapshot.items {
            let previous = old
                .filter(|p| p.snapshot.same_scope(&snapshot))
                .and_then(|p| {
                    let mut items = p.snapshot.items.iter().zip(&p.ids).enumerate();
                    items.find(|(k, (prev, _))| !taken[*k] && item.same_target(prev))
                });
            let previous = previous.map(|(k, (_, &id))| (k, id));
            if let Some((k, _)) = previous {
                taken[k] = true;
            }
            kept.push(previous.map(|(k, _)| k));
            ids.push(previous.map_or_else(|| next(&mut self.serial), |(_, id)| id));
        }
        let mut held = vec![vec![]; ids.len()];
        let mut top = vec![];
        for (item, &id) in snapshot.items.iter().zip(&ids) {
            item.inside.map_or(&mut top, |k| &mut held[k]).push(id);
        }
        for (i, item) in snapshot.items.iter().enumerate() {
            let last = old.zip(kept[i]);
            let before = last.map(|(p, k)| &p.snapshot.items[k]);
            let mut lines = last.map_or(vec![], |(p, k)| p.runs[k].clone());
            if before.is_none_or(|prev| prev.typed != item.typed) {
                let words = item
                    .typed
                    .as_ref()
                    .map_or(&[] as &[_], |t| t.runs.as_slice());
                lines.resize_with(words.len(), || next(&mut self.serial));
                for (n, run) in words.iter().enumerate() {
                    let mut node = run.node.clone();
                    if run.joined {
                        node.set_previous_on_line(lines[n - 1]);
                    }
                    if words.get(n + 1).is_some_and(|next| next.joined) {
                        node.set_next_on_line(lines[n + 1]);
                    }
                    nodes.push((lines[n], node));
                }
            }
            // The item a field leads to may be another one in the same place.
            if before.is_none_or(|prev| {
                prev.node != item.node
                    || prev.typed != item.typed
                    || prev.leads.or(item.leads).is_some()
            }) || last.is_some_and(|(p, k)| p.held[k] != held[i])
            {
                let mut node = whole(item, &lines, &ids);
                if !held[i].is_empty() {
                    node.set_children(held[i].as_slice());
                }
                nodes.push((ids[i], node));
            }
            runs.push(lines);
            if item.focused {
                focus = ids[i];
            }
        }
        // As on the web, a dialog has the keyboard itself until something in
        // it does, so a reader says its name as it opens.
        if focus == ROOT
            && let Some(k) = snapshot.items.iter().rposition(|i| i.node.is_modal())
        {
            focus = ids[k];
        }
        // New messages are told by a node of their own: the rows on screen
        // come and go with scrolling and must not speak. Two messages with
        // the same words are two nodes, so both are heard.
        let mut told: Vec<_> = old.map_or(vec![], |p| p.told.clone());
        told.retain(|(_, since)| since.elapsed() < TOLD);
        if let Some(words) = old.and_then(|p| snapshot.news(&p.snapshot)) {
            self.serial += 1;
            let mut node = Node::new(Role::Status);
            node.set_live(Live::Polite);
            node.set_label(words);
            nodes.push((NodeId(self.serial), node));
            told.push((NodeId(self.serial), Instant::now()));
        }
        if old.is_none_or(|p| {
            p.top != top || p.told != told || p.language != language || p.label != self.label
        }) {
            let mut root = Node::new(Role::Window);
            root.set_label(self.label.as_deref().unwrap_or("Stellarr"));
            root.set_language(language);
            root.set_children(
                top.iter()
                    .chain(told.iter().map(|(id, _)| id))
                    .copied()
                    .collect::<Vec<_>>(),
            );
            nodes.push((ROOT, root));
        }
        let tree = old.is_none().then(|| TreeInfo::new(ROOT));
        self.last = Some(Published {
            snapshot,
            ids,
            held,
            top,
            runs,
            told,
            language,
            label: self.label.clone(),
        });
        Some(TreeUpdate {
            nodes,
            tree,
            tree_id: TreeId::ROOT,
            focus,
        })
    }
}

fn next(serial: &mut u64) -> NodeId {
    *serial += 1;
    NodeId(*serial)
}

/// The item's node, with its lines, the selection and the caret when it is a
/// field. `ids` are the nodes of the items.
fn whole(item: &Item, lines: &[NodeId], ids: &[NodeId]) -> Node {
    let mut node = item.node.clone();
    if let Some(&id) = item.leads.and_then(|k| ids.get(k)) {
        node.set_active_descendant(id);
    }
    if let Some(typed) = &item.typed {
        let at = |(run, character_index): (usize, usize)| TextPosition {
            node: lines[run],
            character_index,
        };
        node.set_children(lines);
        node.set_text_selection(TextSelection {
            anchor: at(typed.anchor),
            focus: at(typed.caret),
        });
    }
    node
}

#[cfg(test)]
mod tests {
    use super::*;
    use accesskit_consumer::{NodeRef, Tree, TreeChangeHandler};
    use stellarr_demo::{ChatScene, Event, Key, Login};

    struct Quiet;
    impl TreeChangeHandler for Quiet {
        fn node_added(&mut self, _: &NodeRef) {}
        fn node_updated(&mut self, _: &NodeRef, _: &NodeRef) {}
        fn focus_moved(&mut self, _: Option<&NodeRef>, _: Option<&NodeRef>) {}
        fn node_removed(&mut self, _: &NodeRef) {}
    }

    #[test]
    fn activation_actions_diff_and_deactivation() {
        let mut bridge = Bridge::default();
        assert!(bridge.update(|| panic!("inactive")).is_none());
        let mut login = Login::new(480, 600, String::new());
        let snapshot = |l: &Login| Snapshot::new(1., Some(l), None);
        bridge.event(WindowEvent::InitialTreeRequested);
        let initial = bridge.update(|| snapshot(&login)).unwrap();
        assert!(initial.tree.is_some());
        assert_ne!(initial.focus, ROOT);
        assert!(bridge.update(|| snapshot(&login)).is_none());
        let event = WindowEvent::ActionRequested(ActionRequest {
            target_tree: TreeId::ROOT,
            target_node: initial.focus,
            action: Action::Focus,
            data: None,
        });
        let mut request = bridge.event(event).unwrap();
        let item = bridge.resolve(&request, &snapshot(&login)).unwrap();
        assert!(item.focus(Some(&mut login), None));
        request.action = Action::Click;
        assert!(bridge.resolve(&request, &snapshot(&login)).is_none());
        request.action = Action::Focus;
        let shown = snapshot(&login);
        let mut others = shown.items.iter().filter(|i| !i.focused);
        assert!(others.any(|i| i.focus(Some(&mut login), None)));
        assert!(bridge.resolve(&request, &snapshot(&login)).is_none());
        let update = bridge.update(|| snapshot(&login)).unwrap();
        assert!(update.nodes.is_empty());
        assert_ne!(update.focus, initial.focus);
        let other = Login::new(480, 600, String::new());
        bridge.update(|| snapshot(&other)).unwrap();
        assert!(bridge.resolve(&request, &snapshot(&other)).is_none());
        let empty = bridge.update(|| Snapshot::new(1., None, None)).unwrap();
        assert_eq!(empty.focus, ROOT);
        assert_eq!(empty.nodes.len(), 1);
        assert!(empty.nodes[0].1.children().is_empty());
        bridge.event(WindowEvent::AccessibilityDeactivated);
        assert!(bridge.last.is_none());
        assert!(bridge.update(|| panic!("deactivated")).is_none());
        bridge.event(WindowEvent::InitialTreeRequested);
        assert!(bridge.update(|| snapshot(&login)).unwrap().tree.is_some());
    }

    #[test]
    fn a_window_names_itself_and_says_so_when_renamed() {
        let mut bridge = Bridge::default();
        bridge.event(WindowEvent::InitialTreeRequested);
        let empty = || Snapshot::new(1., None, None);
        let root = |u: &TreeUpdate| {
            u.nodes
                .iter()
                .find(|(id, _)| *id == ROOT)
                .and_then(|(_, n)| n.label().map(str::to_owned))
        };
        assert_eq!(
            root(&bridge.update(empty).unwrap()).as_deref(),
            Some("Stellarr")
        );
        assert!(bridge.update(empty).is_none());
        bridge.label(Some("Obraz w obrazie · Mira".into()));
        let renamed = bridge.update(empty).unwrap();
        assert_eq!(root(&renamed).as_deref(), Some("Obraz w obrazie · Mira"));
        assert!(bridge.update(empty).is_none());
    }

    /// Each message that comes in the open channel is told once, by a node
    /// that was not there before. Scrolling and an older page tell nothing.
    #[test]
    fn a_message_that_comes_is_told_once_and_scrolling_tells_nothing() {
        use stellarr_demo::Message;
        let ids: Vec<String> = (0..80).map(|i| format!("m{i:02}")).collect();
        let show = |scene: &mut ChatScene, rows: std::ops::Range<usize>| {
            let rows = ids[rows].iter().map(|id| Message {
                raw: None,
                id,
                name: "Mira Lis",
                author_id: "mira",
                created_at: "2026-12-19T17:40:00Z",
                own: false,
                edited: false,
                likes: 0,
                liked: false,
                reply: None,
                content: "Tak",
            });
            scene.snapshot(0, rows, true);
        };
        let mut scene = ChatScene::connected(
            1280,
            600,
            "Klub Nocny".into(),
            "Ada Nowak".into(),
            vec!["ogólny".into()],
        );
        let mut bridge = Bridge::default();
        bridge.event(WindowEvent::InitialTreeRequested);
        let mut told = |scene: &ChatScene| -> Vec<(NodeId, String)> {
            let update = bridge.update(|| Snapshot::new(1., None, Some(scene)));
            let nodes = update.map_or(vec![], |u| u.nodes);
            let live = nodes.iter().filter(|(_, n)| n.live() == Some(Live::Polite));
            live.map(|(id, n)| (*id, n.label().unwrap().to_owned()))
                .collect()
        };
        assert!(told(&scene).is_empty());
        // The first page is not news.
        show(&mut scene, 20..60);
        assert!(told(&scene).is_empty());
        show(&mut scene, 20..61);
        let first = told(&scene);
        assert_eq!(first.len(), 1);
        assert!(first[0].1.ends_with("Tak"), "{first:?}");
        assert!(told(&scene).is_empty(), "told once");
        // The same words again are another message.
        show(&mut scene, 20..62);
        let second = told(&scene);
        assert!(second.len() == 1 && second[0].0 != first[0].0);
        // An older page and scrolling.
        show(&mut scene, 0..62);
        assert!(told(&scene).is_empty());
        scene.event(Event::Move(700, 300), 0);
        for delta in [400, -400] {
            scene.event(Event::Scroll(delta), 0);
            assert!(told(&scene).is_empty());
        }
    }

    /// What a reader has of the message field is what is in it, with the
    /// caret and the selection, after every key.
    #[test]
    fn the_message_field_reads_what_is_typed() {
        let mut scene = ChatScene::connected(
            480,
            620,
            "Klub Nocny".into(),
            "Ada Nowak".into(),
            vec!["ogólny".into()],
        );
        for press in [Event::Move(240, 570), Event::Down, Event::Up] {
            scene.event(press, 0);
        }
        let mut bridge = Bridge::default();
        bridge.event(WindowEvent::InitialTreeRequested);
        let shown = |scene: &ChatScene| Snapshot::new(1., None, Some(scene));
        let mut tree = Tree::new(bridge.update(|| shown(&scene)).unwrap(), true);
        let mut then = |scene: &mut ChatScene, event: Event| {
            scene.event(event, 0);
            if let Some(update) = bridge.update(|| shown(scene)) {
                tree.update_and_process_changes(update, &mut Quiet);
            }
            let state = tree.state();
            let field = state.focus().unwrap();
            let selected = field.text_selection().unwrap();
            let mut before = field.document_range();
            before.set_end(field.text_selection_focus().unwrap());
            (
                field.document_range().text(),
                before.text(),
                selected.text(),
            )
        };
        let words = |a: &str, b: &str, c: &str| (a.to_owned(), b.to_owned(), c.to_owned());
        let long = "Zażółć gęślą jaźń i 👋🏽 pomachaj wszystkim, którzy jeszcze nie śpią";
        assert_eq!(
            then(&mut scene, Event::Text(long.into())),
            words(long, long, "")
        );
        let two = format!("{long}\n");
        assert_eq!(
            then(&mut scene, Event::Text("\n".into())),
            words(&two, &two, "")
        );
        assert_eq!(
            then(&mut scene, Event::Key(Key::SelectAll)),
            words(&two, &two, &two)
        );
        assert_eq!(
            then(&mut scene, Event::Text("Tak".into())),
            words("Tak", "Tak", "")
        );
        assert_eq!(
            then(&mut scene, Event::Extend(Key::Left)),
            words("Tak", "Ta", "k")
        );
        assert_eq!(
            then(&mut scene, Event::Key(Key::Backspace)),
            words("Ta", "Ta", "")
        );
    }

    /// A reader knows which dialog the keyboard is in from the moment it
    /// opens, so it says its name, and that there is none once it is closed.
    #[test]
    fn the_keyboard_stands_in_the_open_dialog() {
        let (server, me) = ("Fotografia".into(), "Piotr".into());
        let mut scene = ChatScene::connected(1280, 800, server, me, vec!["ogólny".into()]);
        let mut bridge = Bridge::default();
        bridge.event(WindowEvent::InitialTreeRequested);
        let shown = |scene: &ChatScene| Snapshot::new(1., None, Some(scene));
        let mut tree = Tree::new(bridge.update(|| shown(&scene)).unwrap(), true);
        let mut dialog = |scene: &ChatScene| {
            if let Some(update) = bridge.update(|| shown(scene)) {
                tree.update_and_process_changes(update, &mut Quiet);
            }
            tree.state().active_dialog().and_then(|d| d.label())
        };
        assert_eq!(dialog(&scene), None);
        let name = "Ustawienia użytkownika";
        let rail = shown(&scene);
        let button = rail.items.iter().find(|i| i.node.label() == Some(name));
        assert!(button.unwrap().focus(None, Some(&mut scene)));
        scene.event(Event::Key(Key::Enter), 0);
        assert_eq!(dialog(&scene).as_deref(), Some(name));
        let open = shown(&scene);
        let mut inside = open.items.iter().filter(|i| !i.focused);
        assert!(inside.any(|i| i.focus(None, Some(&mut scene))));
        assert_eq!(dialog(&scene).as_deref(), Some(name));
        scene.event(Event::Key(Key::Escape), 0);
        assert_eq!(dialog(&scene), None);
    }

    #[test]
    fn stale_click_does_not_follow_a_replaced_server_list() {
        let mut scene = ChatScene::new(1280, 800, 4);
        let mut bridge = Bridge::default();
        let snapshot = |s: &ChatScene| Snapshot::new(1., None, Some(s));
        let set = |s: &mut ChatScene| s.servers(vec!["Same".into(), "Same".into()], 0);
        set(&mut scene);
        bridge.event(WindowEvent::InitialTreeRequested);
        let initial = bridge.update(|| snapshot(&scene)).unwrap();
        let servers: Vec<_> = initial
            .nodes
            .iter()
            .filter(|(_, n)| n.label() == Some("Same"))
            .collect();
        assert_eq!(servers.len(), 2);
        assert_ne!(servers[0].0, servers[1].0);
        let click = ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: servers[1].0,
            data: None,
        };
        let item = bridge.resolve(&click, &snapshot(&scene)).unwrap();
        assert!(item.focus(None, Some(&mut scene)));
        bridge.update(|| snapshot(&scene));
        set(&mut scene);
        assert!(bridge.resolve(&click, &snapshot(&scene)).is_none());
        bridge.update(|| snapshot(&scene));
        assert!(bridge.resolve(&click, &snapshot(&scene)).is_none());
    }

    #[test]
    #[ignore = "manual CPU benchmark"]
    fn accessibility_cost() {
        use std::{hint::black_box, time::Instant};
        // Inactive, active with nothing new, and active with the focus
        // moving on every check, which matches every item again.
        let runs = [(false, false), (true, false), (true, true)];
        for ((width, height), (active, moving)) in [(1280, 800), (2560, 1600)]
            .into_iter()
            .flat_map(|size| runs.map(|run| (size, run)))
        {
            let mut scene = ChatScene::new(width, height, 1000);
            let mut bridge = Bridge::default();
            if active {
                bridge.event(WindowEvent::InitialTreeRequested);
            }
            let mut times = vec![];
            let batch = if active { 10 } else { 1000 };
            let mut items = 0;
            let stops = Snapshot::new(1., None, Some(&scene)).items;
            let mut stops = stops.iter().cycle();
            for i in 0..110 {
                let t = Instant::now();
                for _ in 0..batch {
                    if moving {
                        stops.any(|i| i.focus(None, Some(&mut scene)));
                    }
                    let update = black_box(&mut bridge)
                        .update(|| Snapshot::new(1., None, Some(black_box(&scene))));
                    items = items.max(update.map_or(0, |u| u.nodes.len()));
                }
                if i >= 10 {
                    times.push(t.elapsed().as_nanos() / batch);
                }
            }
            times.sort_unstable();
            let n = bridge.last.as_ref().map_or(0, |p| p.ids.len());
            println!(
                "{width}x{height} active={active}, moving={moving}, {n} items, \
                 batch={batch}, ns per check p50={} p95={} max={}",
                times[49], times[94], times[99]
            );
            black_box(items);
        }
    }
}
