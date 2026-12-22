pub(super) mod import;
use super::*;
pub(super) use stellarr_client::chat_ops::servers::View;
impl ChatScene {
    pub fn add_server(&mut self, name: String) {
        self.shell.servers.push(name)
    }
}
