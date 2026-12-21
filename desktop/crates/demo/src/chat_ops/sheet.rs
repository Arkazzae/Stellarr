//! Server settings as the web's pane sheet. The navigation offers only the
//! panes the viewer's permissions can use. Every write goes through the same
//! client operations as the member menu and the list dialogs, and the API
//! checks permissions and role hierarchy again.
use super::*;
mod frame;
mod panes;
#[cfg(test)]
mod tests;
use frame::Hit;
use panes::Act;
use stellarr_client::chat_ops::admin::{
    Context, Panel, Request,
    access::{Action as Access, Entry},
    assets::{self, Action as Assets, Emoji, Image},
};
use stellarr_client::chat_ops::moderation::{Ban, Invite, View as Moderated};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Pane {
    #[default]
    Overview,
    Channels,
    Emoji,
    Sounds,
    Members,
    Roles,
    Invites,
    Bans,
    Audit,
    Webhooks,
    Bots,
}
impl Pane {
    pub(crate) const ALL: [Self; 11] = [
        Self::Overview,
        Self::Channels,
        Self::Emoji,
        Self::Sounds,
        Self::Members,
        Self::Roles,
        Self::Invites,
        Self::Bans,
        Self::Audit,
        Self::Webhooks,
        Self::Bots,
    ];
    fn group(self) -> usize {
        match self {
            Self::Overview | Self::Channels | Self::Emoji | Self::Sounds => 0,
            Self::Webhooks | Self::Bots => 2,
            _ => 1,
        }
    }
    fn caption(group: usize) -> &'static str {
        [
            web!("srv.group.server"),
            web!("srv.group.people"),
            web!("srv.group.integrations"),
        ][group]
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Overview => web!("srv.nav.overview"),
            Self::Channels => web!("srv.nav.channels"),
            Self::Emoji => web!("srv.nav.emoji"),
            Self::Sounds => web!("srv.nav.soundboard"),
            Self::Members => web!("srv.nav.members"),
            Self::Roles => web!("srv.nav.roles"),
            Self::Invites => web!("srv.nav.invites"),
            Self::Bans => web!("srv.nav.bans"),
            Self::Audit => web!("srv.nav.audit"),
            Self::Webhooks => web!("srv.nav.webhooks"),
            Self::Bots => web!("srv.nav.bots"),
        }
    }
    fn detail(self) -> &'static str {
        match self {
            Self::Overview => web!("srv.detail.overview"),
            Self::Channels => web!("srv.detail.channels"),
            Self::Emoji => web!("srv.detail.emoji"),
            Self::Sounds => web!("srv.detail.soundboard"),
            Self::Members => web!("srv.detail.members"),
            Self::Roles => web!("srv.detail.roles"),
            Self::Invites => web!("srv.detail.invites"),
            Self::Bans => web!("srv.detail.bans"),
            Self::Audit => web!("srv.detail.audit"),
            Self::Webhooks => web!("srv.detail.webhooks"),
            Self::Bots => web!("srv.detail.bots"),
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Self::Overview => "server",
            Self::Channels => "hash2",
            Self::Emoji => "smiley",
            Self::Sounds => "board",
            Self::Members => "users",
            Self::Roles => "shield",
            Self::Invites => "link",
            Self::Bans => "ban",
            Self::Audit => "clipboard",
            Self::Webhooks => "plug",
            Self::Bots => "bot",
        }
    }
}

/// What a request in flight was for. The worker answers chat operations in
/// the order they were sent, so the sheet pairs answers with this queue. The
/// scene hands the app one operation per input, so requests wait in an
/// outbox until the action slot is free.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wait {
    Load,
    List(Pane),
    Save,
    Write,
}

/// A typed form: the drafts, what is saved, and the role editor's extras.
#[derive(Default)]
pub(super) struct Form {
    fields: Vec<Draft>,
    base: Vec<String>,
    perms: Vec<String>,
    base_perms: Vec<String>,
    color: String,
    base_color: String,
}
impl Form {
    fn new(values: Vec<String>, perms: Vec<String>, color: String) -> Self {
        let mut form = Self {
            base: values,
            base_perms: perms,
            base_color: color,
            ..Self::default()
        };
        form.reset();
        form
    }
    fn reset(&mut self) {
        self.fields = self
            .base
            .iter()
            .map(|v| Draft {
                caret: v.len(),
                body: v.clone(),
                anchor: None,
            })
            .collect();
        self.perms.clone_from(&self.base_perms);
        self.color.clone_from(&self.base_color);
    }
    fn dirty(&self) -> bool {
        let sorted = |v: &[String]| {
            let mut v = v.to_vec();
            v.sort();
            v
        };
        self.fields
            .iter()
            .map(|f| f.body.as_str())
            .ne(self.base.iter().map(String::as_str))
            || self.color != self.base_color
            || sorted(&self.perms) != sorted(&self.base_perms)
    }
    fn value(&self, i: usize) -> &str {
        self.fields.get(i).map_or("", |f| f.body.trim())
    }
}

/// A question card over the sheet. Nothing is sent until it is confirmed.
pub(super) struct Confirm {
    title: String,
    detail: String,
    button: String,
    act: Act,
    /// The exact text that must be typed first, such as the server's name.
    typed: Option<String>,
    field: Draft,
}

#[derive(Default)]
pub(crate) struct Sheet {
    pub(crate) open: bool,
    pane: Pane,
    /// The connection the sheet's requests went to.
    chat: usize,
    queue: std::collections::VecDeque<Wait>,
    outbox: std::collections::VecDeque<(Wait, Op)>,
    context: Option<Box<Context>>,
    invites: Option<Vec<Invite>>,
    bans: Option<Vec<Ban>>,
    audit: Option<Vec<Entry>>,
    audit_more: bool,
    emoji: Option<Vec<Emoji>>,
    board: Option<Arc<stellarr_client::voice::board::Board>>,
    /// The role editor: `Some(None)` makes a new role.
    role: Option<Option<String>>,
    form: Form,
    blocked: bool,
    nudges: u32,
    saved: bool,
    error: String,
    confirm: Option<Confirm>,
    focus: Option<Hit>,
    pressed: Option<Hit>,
    scroll: i32,
    strip: i32,
    query: Draft,
    picking: Option<Image>,
    /// A pane asked for before the sheet knew whether the viewer owns the
    /// server.
    wanted: Option<Pane>,
    /// The roles offered by the open role question, as names and IDs.
    choices: Vec<(String, String)>,
    /// A list dialog opened from a pane; the sheet reloads once it closes.
    stale: bool,
}
impl Sheet {
    fn waits(&self) -> impl Iterator<Item = Wait> + '_ {
        self.queue
            .iter()
            .copied()
            .chain(self.outbox.iter().map(|o| o.0))
    }
    fn waiting(&self, wait: Wait) -> bool {
        self.waits().any(|w| w == wait)
    }
    fn busy(&self) -> bool {
        self.waits().any(|w| matches!(w, Wait::Save | Wait::Write))
    }
    fn dirty(&self) -> bool {
        self.form.dirty()
    }
    fn role(&self, id: &str) -> Option<&stellarr_client::chat_ops::admin::Role> {
        self.context.as_ref()?.roles.iter().find(|r| r.id == id)
    }
}

impl ChatScene {
    fn can(&self, key: &str) -> bool {
        self.suggestions.allowed(key) || self.suggestions.allowed("administrator")
    }
    fn owner(&self) -> bool {
        self.sheet
            .context
            .as_ref()
            .and_then(|c| c.owner())
            .is_some_and(|m| !self.shell.me_id.is_empty() && m.user.id == self.shell.me_id)
    }
    /// Whether the viewer can use anything on a pane. Integrations are the
    /// owner's, as on the web.
    pub(crate) fn pane_offered(&self, pane: Pane) -> bool {
        use Pane::*;
        match pane {
            Overview | Emoji | Sounds | Invites => self.can("manageServer"),
            Channels => self.can("manageChannels"),
            Members => {
                self.can("manageMembers") || self.can("moderateMembers") || self.can("manageBans")
            }
            Roles => self.can("manageRoles"),
            Bans => self.can("manageBans"),
            Audit => self.can("viewAuditLog"),
            Webhooks | Bots => self.can("manageServer") && self.owner(),
        }
    }
    pub(crate) fn can_open_server_settings(&self) -> bool {
        Pane::ALL.into_iter().any(|p| self.pane_offered(p))
    }
    fn offered(&self) -> Vec<Pane> {
        Pane::ALL
            .into_iter()
            .filter(|p| self.pane_offered(*p))
            .collect()
    }
    /// Opens server settings on a pane, or on the first pane the viewer can
    /// use. A member with nothing to manage gets no dialog, and the answer is
    /// false. While a list dialog waits for its answer nothing opens.
    pub(crate) fn open_server_settings(&mut self, pane: Pane) -> bool {
        if self.live.is_none() || !self.can_open_server_settings() {
            return false;
        }
        if self.tools.busy {
            self.notice(wait_first());
            return true;
        }
        let mut queue = std::mem::take(&mut self.sheet.queue);
        if self.sheet.chat != self.active {
            queue.clear();
        }
        self.sheet = Sheet {
            open: true,
            chat: self.active,
            queue,
            ..Sheet::default()
        };
        self.tools = Tools::default();
        self.appearance.open = false;
        self.shell.drawer = false;
        self.sheet.pane = if self.pane_offered(pane) {
            pane
        } else {
            self.sheet.wanted = Some(pane);
            self.offered()[0]
        };
        self.sheet_send(Wait::Load, Op::Admin(Request::Sheet));
        self.load_form();
        self.flush_sheet();
        true
    }
    pub(crate) fn close_server_settings(&mut self) {
        let queue = std::mem::take(&mut self.sheet.queue);
        self.sheet = Sheet {
            chat: self.sheet.chat,
            queue,
            ..Sheet::default()
        };
    }
    fn sheet_send(&mut self, wait: Wait, op: Op) {
        if matches!(wait, Wait::Save | Wait::Write) {
            self.sheet.error.clear();
            self.sheet.saved = false;
        }
        self.sheet.outbox.push_back((wait, op));
    }
    /// Hands the next request to the app once nothing else holds the action
    /// slot and no list dialog waits for its own answer.
    pub(super) fn flush_sheet(&mut self) {
        if self.action.is_some() || self.tools.busy || !self.sheet.open {
            return;
        }
        if let Some((wait, op)) = self.sheet.outbox.pop_front() {
            self.sheet.queue.push_back(wait);
            self.action = Some(Action::Chat(self.sheet.chat, op));
        }
    }
    fn enter_pane(&mut self) {
        self.load_form();
        self.request_list();
    }
    /// Asks again for a list the pane shows when the sheet's own read left
    /// it out, such as one that failed to load.
    fn request_list(&mut self) {
        use Pane::*;
        let s = &self.sheet;
        if s.context.is_none() || s.waiting(Wait::Load) {
            return;
        }
        let (wait, op) = match s.pane {
            Invites if s.invites.is_none() => (Wait::List(Invites), Op::Moderate(Task::Invites)),
            Bans if s.bans.is_none() => (Wait::List(Bans), Op::Moderate(Task::Bans)),
            Audit if s.audit.is_none() => (
                Wait::List(Audit),
                Op::Admin(Request::Access(Access::Audit(None))),
            ),
            Emoji if s.emoji.is_none() => {
                (Wait::List(Emoji), Op::Admin(Request::Assets(Assets::List)))
            }
            Sounds if s.board.is_none() => (
                Wait::List(Sounds),
                Op::Board(Box::new(stellarr_client::voice::board::Request::Load)),
            ),
            _ => return,
        };
        if !s.waiting(wait) {
            self.sheet_send(wait, op)
        }
    }
    /// Starts the pane's form from what is saved.
    fn load_form(&mut self) {
        let s = &mut self.sheet;
        s.form = match (s.pane, &s.role, &s.context) {
            (Pane::Overview, _, Some(c)) => Form::new(
                vec![
                    c.menu.server.name.clone(),
                    c.menu.server.description.clone(),
                ],
                vec![],
                String::new(),
            ),
            (Pane::Roles, Some(None), _) => Form::new(
                vec![String::new()],
                vec![
                    "viewChannel".into(),
                    "sendMessages".into(),
                    "attachFiles".into(),
                    "addReactions".into(),
                    "connect".into(),
                ],
                "#8b7cf6".into(),
            ),
            (Pane::Roles, Some(Some(id)), Some(c)) => match c.roles.iter().find(|r| &r.id == id) {
                Some(r) => Form::new(vec![r.name.clone()], r.permissions.clone(), r.color.clone()),
                None => Form::default(),
            },
            (Pane::Emoji, ..) => Form::new(vec![String::new()], vec![], String::new()),
            _ => Form::default(),
        };
        s.blocked = false;
    }
    /// Runs `then` unless a draft would be lost; the save bar says why.
    fn guarded(&mut self, then: impl FnOnce(&mut Self)) {
        if self.sheet.dirty() {
            self.sheet.blocked = true;
            self.sheet.nudges += 1;
            return;
        }
        then(self)
    }
    fn select_pane(&mut self, pane: Pane) {
        self.guarded(|c| {
            if c.sheet.pane == pane && c.sheet.role.is_none() {
                return;
            }
            c.sheet.pane = pane;
            c.sheet.role = None;
            c.sheet.scroll = 0;
            c.sheet.error.clear();
            c.sheet.saved = false;
            c.sheet.confirm = None;
            c.sheet.picking = None;
            c.enter_pane();
        })
    }
    /// Keeps the open sheet within what the viewer may still do. A pane whose
    /// permission went away closes with its draft; no pane left closes all.
    pub(crate) fn recheck_sheet(&mut self) {
        if !self.sheet.open {
            return;
        }
        if self.sheet.stale && !self.tools.is_open() {
            self.sheet.stale = false;
            self.reload_sheet();
        }
        if self.pane_offered(self.sheet.pane) {
            return;
        }
        let offered = self.offered();
        let Some(first) = offered.first() else {
            self.close_server_settings();
            self.notice(tr!(
                "Nie masz już dostępu do ustawień serwera.",
                "You no longer have access to server settings.",
                "Kein Zugriff mehr auf die Servereinstellungen."
            ));
            return;
        };
        let s = &mut self.sheet;
        s.pane = *first;
        s.role = None;
        s.confirm = None;
        s.scroll = 0;
        s.error = if s.form.dirty() {
            tr!(
                "Twoje uprawnienia się zmieniły. Niezapisane zmiany odrzucono.",
                "Your permissions changed. Unsaved changes were discarded.",
                "Deine Rechte haben sich geändert. Ungespeicherte Änderungen wurden verworfen."
            )
        } else {
            tr!(
                "Twoje uprawnienia się zmieniły.",
                "Your permissions changed.",
                "Deine Rechte haben sich geändert."
            )
        }
        .into();
        s.form = Form::default();
        self.enter_pane();
    }
    /// Reads everything again. Lists stay on screen until the answer.
    fn reload_sheet(&mut self) {
        if !self.sheet.outbox.iter().any(|o| o.0 == Wait::Load) {
            self.sheet_send(Wait::Load, Op::Admin(Request::Sheet));
        }
    }
    /// Takes the answer to a request the sheet sent; anything else is left
    /// for the list dialogs.
    pub(super) fn sheet_result(&mut self, i: usize, result: ResultView) -> Option<ResultView> {
        if self.sheet.chat != i {
            return Some(result);
        }
        let Some(wait) = self.sheet.queue.pop_front() else {
            return Some(result);
        };
        if !self.sheet.open {
            return None;
        }
        let s = &mut self.sheet;
        match (wait, result) {
            (_, ResultView::Error(e)) => {
                s.error = language::worker_message(e).into();
                if matches!(wait, Wait::Save | Wait::Write) {
                    // Undo what was shown early. A role deleted elsewhere
                    // also answers with an error; the reload closes its editor.
                    self.reload_sheet();
                }
            }
            (_, ResultView::Admin(Panel::Sheet(mut context))) => {
                let editing = s.role.clone();
                s.invites = context.invites.take();
                s.bans = context.bans.take();
                s.audit_more = context.audit.as_ref().is_some_and(|a| a.len() >= 50);
                s.audit = context.audit.take();
                s.emoji = context.emoji.take();
                s.board = context.board.take().map(Arc::new);
                s.context = Some(context);
                if let Some(Some(id)) = editing
                    && s.role(&id).is_none()
                {
                    s.role = None;
                    s.form = Form::default();
                    s.error = tr!(
                        "Tę rolę usunięto. Zmiany odrzucono.",
                        "This role was deleted. Changes were discarded.",
                        "Diese Rolle wurde gelöscht. Änderungen verworfen."
                    )
                    .into();
                } else if !s.form.dirty() {
                    self.load_form();
                }
                if let Some(pane) = self.sheet.wanted.take()
                    && self.pane_offered(pane)
                    && !self.sheet.dirty()
                {
                    self.sheet.pane = pane;
                    self.load_form();
                }
                self.recheck_sheet();
                self.request_list();
            }
            (_, ResultView::Admin(Panel::UpdatedServer(server))) => {
                self.rename_server(self.shell.server, server.name.clone());
                if let Some(c) = &mut self.sheet.context {
                    c.menu.server = server;
                }
                self.sheet.saved = wait == Wait::Save;
                self.load_form();
            }
            (_, ResultView::Admin(Panel::UpdatedRole(role))) => {
                s.saved = true;
                s.role = Some(Some(role.id.clone()));
                if let Some(c) = &mut s.context {
                    match c.roles.iter_mut().find(|r| r.id == role.id) {
                        Some(r) => *r = role,
                        None => c.roles.push(role),
                    }
                }
                self.load_form();
            }
            (_, ResultView::Admin(Panel::Assets(view))) => {
                s.emoji = Some(view.emoji);
                if let Some(c) = &mut s.context {
                    c.menu.server.icon_url = view.server.icon_url.clone();
                }
                let i = self.shell.server;
                self.server_icon(i, view.server.icon_url);
                if wait == Wait::Write {
                    self.sheet.form = Form::new(vec![String::new()], vec![], String::new());
                }
            }
            (
                _,
                ResultView::Admin(Panel::Access(
                    stellarr_client::chat_ops::admin::access::View::Audit(rows),
                )),
            ) => {
                s.audit_more = rows.len() >= 50;
                match &mut s.audit {
                    Some(list) if wait == Wait::Write => list.extend(rows),
                    _ => s.audit = Some(rows),
                }
            }
            (_, ResultView::Moderated(Moderated::Invites(list))) => s.invites = Some(list),
            (_, ResultView::Moderated(Moderated::Bans(list))) => s.bans = Some(list),
            (_, ResultView::Moderated(Moderated::Created(invite))) => {
                s.invites.get_or_insert_with(Vec::new).insert(0, invite)
            }
            (_, ResultView::Moderated(Moderated::Friends(invite, server, people))) => {
                self.tools.moderation(
                    Moderated::Friends(invite, server, people),
                    &self.shell.me_id,
                );
                self.sheet.stale = true;
            }
            (_, ResultView::Moderated(_) | ResultView::Done) => {
                // A write landed; read again what it may have changed.
                self.reload_sheet();
            }
            (_, ResultView::Board(view)) => {
                if let stellarr_client::voice::board::View::Board(board) = *view {
                    s.board = Some(Arc::new(board));
                }
            }
            // Answers the sheet does not show.
            _ => {}
        }
        None
    }
    /// The image picker's answer, for an icon or an emoji being added.
    pub(super) fn sheet_image(&mut self, path: PathBuf) -> bool {
        if !self.sheet.open {
            return false;
        }
        let Some(target) = self.sheet.picking.take() else {
            return false;
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let what = match &target {
            Image::Icon(_) => tr!("Ikona serwera", "Server icon", "Serversymbol").to_owned(),
            Image::Emoji(code) => format!(":{code}:"),
        };
        self.sheet.confirm = Some(Confirm {
            title: tr!("Wysłać obraz?", "Upload image?", "Bild hochladen?").into(),
            detail: tr_fmt!(
                "{what} · {name}. Obraz zobaczą wszyscy członkowie serwera.",
                "{what} · {name}. Everyone on the server will see this image.",
                "{what} · {name}. Alle Mitglieder des Servers sehen dieses Bild."
            ),
            button: tr!("Wyślij obraz", "Upload image", "Bild hochladen").into(),
            act: Act::Upload(target, path),
            typed: None,
            field: Draft::default(),
        });
        true
    }
    pub(crate) fn sheet_close_requested(&mut self) {
        if self.sheet.confirm.take().is_some() {
            return;
        }
        if self.sheet.role.is_some() {
            self.guarded(|c| {
                c.sheet.role = None;
                c.sheet.form = Form::default();
                c.sheet.error.clear();
            });
            return;
        }
        self.guarded(Self::close_server_settings)
    }
    fn save_sheet(&mut self) {
        if self.sheet.busy() {
            return;
        }
        let f = &self.sheet.form;
        let request = match (self.sheet.pane, &self.sheet.role) {
            (Pane::Overview, _) => {
                if f.value(0).is_empty() {
                    self.sheet.error =
                        tr!("Wpisz nazwę.", "Enter a name.", "Namen eingeben.").into();
                    return;
                }
                Request::Server(f.value(0).into(), f.value(1).into())
            }
            (Pane::Roles, Some(id)) => {
                if f.value(0).is_empty() {
                    self.sheet.error =
                        tr!("Wpisz nazwę.", "Enter a name.", "Namen eingeben.").into();
                    return;
                }
                Request::Role(
                    id.clone(),
                    f.value(0).into(),
                    f.color.clone(),
                    f.perms.clone(),
                )
            }
            _ => return,
        };
        self.sheet.blocked = false;
        self.sheet_send(Wait::Save, Op::Admin(request));
    }
    fn sheet_ask(
        &mut self,
        title: impl Into<String>,
        detail: impl Into<String>,
        button: impl Into<String>,
        act: Act,
    ) {
        self.sheet.confirm = Some(Confirm {
            title: title.into(),
            detail: detail.into(),
            button: button.into(),
            act,
            typed: None,
            field: Draft::default(),
        });
    }
    /// Opens one of the list dialogs over the sheet for a flow the sheet does
    /// not draw itself, such as issuing a webhook address or a typed transfer.
    fn hand_off(&mut self, request: Request) {
        if !self.sheet.queue.is_empty() {
            self.sheet.error = wait_first().into();
            return;
        }
        self.sheet.stale = true;
        self.tools.show(
            tr!("Wczytywanie…", "Loading…", "Wird geladen…"),
            "",
            vec![admin::request(web!("room.retry"), request)],
        );
        self.choose(0);
    }
}
fn wait_first() -> &'static str {
    tr!(
        "Poczekaj na zakończenie poprzedniej zmiany.",
        "Wait for the previous change to finish.",
        "Warte, bis die vorige Änderung fertig ist."
    )
}
