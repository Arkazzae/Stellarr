//! Finding a server, as the web's dialog: a field for an invite code or
//! link, and the public servers the viewer has not joined, searched by name
//! and description. Joining switches to the server; a refusal keeps the
//! dialog open with why.
use super::*;
use stellarr_client::chat_ops::servers::{self, Listing, Request as Servers, View as Directory};

/// What the directory read: the servers, or why they could not be read.
pub(super) type Listed = Option<Result<Vec<Listing>, &'static str>>;

impl ChatScene {
    /// Opens the dialog and reads the public servers anew, as the web does
    /// each time it opens.
    pub(crate) fn open_discover(&mut self) {
        if self.open_dialog(Scope::Discover) {
            self.sheet_send(Wait::Directory, Op::Servers(Servers::Discover));
            self.flush_sheet();
        }
    }
    /// Tells the scene which server's address it is signed in to.
    pub fn signed_in_to(&mut self, origin: &str) {
        self.home = origin.into();
    }
    /// Opens the dialog with an invite link to this very server in its field
    /// and the keyboard on the button that joins. False for another address.
    pub(crate) fn open_own_invite(&mut self, link: &str) -> bool {
        let Some(link) = stellarr_client::chat_ops::own_invite(link, &self.home) else {
            return false;
        };
        if !self.tools.busy {
            self.tools = Tools::default();
        }
        self.open_discover();
        if self.sheet.open && self.sheet.scope == Scope::Discover {
            self.sheet.loose = vec![Draft::kept(&link)];
            self.sheet.focus = Some(Hit::Act(Act::JoinInvite));
        }
        true
    }
    fn joining(&self) -> bool {
        self.sheet.waiting(Wait::Join)
    }
    pub(super) fn directory_acts(&mut self, act: Act) {
        let busy = self.joining();
        match act {
            Act::JoinServer(id) if !busy => {
                self.sheet.error.clear();
                self.sheet.joining = Some(id.clone());
                self.sheet_send(Wait::Join, Op::Servers(Servers::Join(id)));
            }
            Act::JoinInvite if !busy => {
                let link = self.sheet.loose.first().map_or("", |f| f.body.trim());
                if link.is_empty() {
                    return;
                }
                let op = Op::Servers(Servers::Invite(link.into()));
                self.sheet.error.clear();
                self.sheet.joining = None;
                self.sheet_send(Wait::Join, op);
            }
            Act::RetryDirectory if !self.sheet.waiting(Wait::Directory) => {
                self.sheet.listing = None;
                self.sheet_send(Wait::Directory, Op::Servers(Servers::Discover));
            }
            Act::CloseDialog => self.sheet_close_requested(),
            _ => {}
        }
    }
    /// Where the server list puts a server just joined, as the app tells it.
    pub(crate) fn directory_destination(&mut self, index: Option<usize>) {
        let s = &self.sheet;
        let waits = match s.scope {
            Scope::Discover => self.joining(),
            Scope::NewServer => self.creating(),
            _ => false,
        };
        if s.open && waits {
            self.sheet.joined_at = index;
        }
    }
    pub(super) fn directory_read(&mut self, wait: Wait, result: Result<Directory, &'static str>) {
        match (wait, result) {
            (Wait::Directory, Ok(Directory::Public(list))) => self.sheet.listing = Some(Ok(list)),
            (Wait::Directory, Err(e)) => self.sheet.listing = Some(Err(e)),
            (Wait::Join, Ok(Directory::Joined(_))) => {
                let at = self.sheet.joined_at.take();
                self.close_server_settings();
                if let Some(i) = at
                    && self.show_server_side()
                {
                    self.action = Some(Action::Server(i));
                }
            }
            (Wait::Join, Err(e)) => {
                let invite = self.sheet.joining.take().is_none();
                self.sheet.error = if invite && e == servers::INVITE_INVALID {
                    web!("shell.inviteInvalidDetail")
                } else {
                    web!("shell.serverJoinFailed")
                }
                .into();
            }
            _ => {}
        }
    }
}
