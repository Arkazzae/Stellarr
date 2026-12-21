pub(super) mod import;
use super::*;
use stellarr_client::chat_ops::servers::View;
/// The Discord import's first row, for the create dialog's button.
pub(super) fn import_entry() -> Choice {
    import::menu()
}
/// The way back from the import to the dialog it was opened from.
fn creation() -> Choice {
    (web!("shell.createServer").into(), Pick::NewServer)
}
/// The directory and create dialogs read their own answers; only the
/// import's land here.
pub(super) fn show(t: &mut Tools, view: View) {
    if let View::Import(reply) = view {
        import::receive(t, *reply)
    }
}
impl ChatScene {
    pub fn add_server(&mut self, name: String) {
        self.shell.servers.push(name)
    }
}
