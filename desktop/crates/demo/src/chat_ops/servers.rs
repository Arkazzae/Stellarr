pub(super) mod import;
use super::*;
use stellarr_client::chat_ops::servers::View;
#[derive(Clone)]
pub(super) enum Step {
    Menu,
    /// The web's dialogs, which the list hands over to.
    Find,
    New,
}
fn local(label: impl Into<String>, step: Step) -> Choice {
    (label.into(), Pick::Servers(step))
}
pub(super) fn menu() -> Choice {
    local(
        tr!(
            "Serwery · znajdź lub utwórz",
            "Find or create servers",
            "Server suchen oder erstellen"
        ),
        Step::Menu,
    )
}
/// The Discord import's first row, for the create dialog's button.
pub(super) fn import_entry() -> Choice {
    import::menu()
}
/// The directory and create dialogs read their own answers; only the
/// import's land here.
pub(super) fn show(t: &mut Tools, view: View) {
    if let View::Import(reply) = view {
        import::receive(t, *reply)
    }
}
/// The list of ways to a server: the web's two dialogs and the import.
pub(super) fn list(t: &mut Tools) {
    t.show(
        tr!("Serwery", "Servers", "Server"),
        "",
        vec![
            local(web!("shell.findServers"), Step::Find),
            local(web!("shell.createServer"), Step::New),
            import::menu(),
        ],
    );
}
impl ChatScene {
    pub fn add_server(&mut self, name: String) {
        self.shell.servers.push(name)
    }
}
#[test]
fn the_list_hands_over_to_the_web_dialogs() {
    use super::sheet::Scope;
    use stellarr_client::chat_ops::servers::Request;
    let mut s = ChatScene::connected(
        1280,
        800,
        "Stellarr".into(),
        "Ada".into(),
        vec!["ogólny".into()],
    );
    list(&mut s.tools);
    s.choose(0);
    assert!(!s.tools.is_open());
    assert!(matches!(s.sheet_target(), Some((Scope::Discover, ..))));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Servers(Request::Discover)))
    ));
    list(&mut s.tools);
    s.choose(1);
    assert!(!s.tools.is_open());
    assert!(matches!(s.sheet_target(), Some((Scope::NewServer, ..))));
    assert!(s.take_action().is_none());
}
