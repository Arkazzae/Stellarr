use accesskit::{Action, ActionRequest, Live, Node, NodeId, Role, TreeId, TreeInfo, TreeUpdate};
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
            let id = match previous {
                Some((k, (prev, &id))) => {
                    taken[k] = true;
                    if item.node != prev.node {
                        nodes.push((id, item.node.clone()));
                    }
                    id
                }
                None => {
                    self.serial += 1;
                    let id = NodeId(self.serial);
                    nodes.push((id, item.node.clone()));
                    id
                }
            };
            if item.focused {
                focus = id;
            }
            ids.push(id);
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
            p.ids != ids || p.told != told || p.language != language || p.label != self.label
        }) {
            let mut root = Node::new(Role::Window);
            root.set_label(self.label.as_deref().unwrap_or("Stellarr"));
            root.set_language(language);
            root.set_children(
                ids.iter()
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

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_demo::{ChatScene, Event, Login};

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
        login.event(Event::Tab { reverse: false });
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
            for i in 0..110 {
                let t = Instant::now();
                for _ in 0..batch {
                    if moving {
                        scene.event(Event::Tab { reverse: false }, 0);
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
