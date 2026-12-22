//! The server's roles, the web's `RolesPane`: the default one on its own,
//! then the others with how many hold them, and the editor a role opens to
//! in place of the list. What each permission is called is here too.
use super::frame::{Frame, Paint};
use super::panes::{Block, Control, Tone, button, tint};
use super::piece::{Drawn, Piece, Said};
use super::rows::{self, End, Row};
use super::*;
use crate::controls::{Anchor, Colour, Place, State, Tint};
use stellarr_client::chat_ops::{admin::Role, moderation::Member};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, centred, centred_in};

/// A role made here starts with this colour and no permissions.
const NEW_COLOR: &str = "#8b7cf6";
/// `ACCENT_SWATCHES`: the colours offered beside one's own, and their names.
fn swatches() -> [(&'static str, &'static str); 9] {
    [
        ("#8b7cf6", web!("theme.accent.indigo")),
        ("#9146ff", web!("theme.accent.violet")),
        ("#e93d82", web!("theme.accent.pink")),
        ("#e5484d", web!("theme.accent.red")),
        ("#f76b15", web!("theme.accent.orange")),
        ("#1db954", web!("theme.accent.green")),
        ("#12a594", web!("theme.accent.teal")),
        ("#1a9fff", web!("theme.accent.blue")),
        ("#58a6ff", web!("theme.accent.sky")),
    ]
}
pub(super) fn people(n: usize) -> String {
    language::counted(
        n as u64,
        ["osoba", "osoby", "osób"],
        ["person", "people"],
        ["Person", "Personen"],
    )
}
fn holders<'a>(c: &'a Context, id: &str) -> Vec<&'a Member> {
    let held = |m: &&Member| m.role_id == id || m.role_ids.iter().any(|r| r == id);
    c.members.iter().filter(held).collect()
}
/// What happens to those who hold a role once it is deleted.
pub(super) fn after_delete(c: &Context, id: &str) -> String {
    match holders(c, id).len() {
        0 => web!("srv.roles.deleteNobody").into(),
        n => language::filled(
            web_form!("srv.roles.deleteFallback"),
            &[("people", &people(n))],
        ),
    }
}
/// `RoleMark`: a shield in the role's colour, the owner's a crown.
pub(super) fn mark(role: &Role) -> &'static str {
    if role.is_owner { "crown" } else { "shield" }
}

pub(super) fn roles(c: &Context, off: bool, b: &mut Vec<Block>) {
    let fallback = |r: &&Role| r.is_system && !r.is_owner;
    let row = |r: &Role, detail: &'static str| {
        Block::Own(Box::new(Line {
            id: r.id.clone(),
            name: r.name.clone(),
            detail,
            color: tint(&r.color).unwrap_or(BRAND),
            mark: mark(r),
            // Everybody has the role a server gives by default.
            count: if fallback(&r) {
                c.members.len()
            } else {
                holders(c, &r.id).len()
            },
        }))
    };
    if let Some(r) = c.roles.iter().find(fallback) {
        b.push(Block::Section(web!("srv.roles.default").into()));
        b.push(row(r, web!("srv.roles.defaultDetail")));
    }
    let others: Vec<_> = c.roles.iter().filter(|r| !fallback(r)).collect();
    let title = web!("server.roles");
    b.push(Block::Counted(title.into(), others.len().to_string()));
    b.push(Block::Own(Box::new(Columns)));
    b.extend(others.into_iter().map(|r| row(r, "")));
    let new = button(web!("settings.newRole"), Act::NewRole, Tone::Plain);
    b.push(Block::Foot(
        web!("srv.roles.note").into(),
        vec![new.icon("plus", 15).off(off)],
    ));
}

impl ChatScene {
    pub(super) fn role_editor(&self, c: &Context, role: &Role, b: &mut Vec<Block>) {
        let locked = role.is_owner;
        b.push(Block::Back(web!("srv.roles.back").into()));
        if locked {
            b.push(Block::Note(web!("srv.roles.ownerLock").into()))
        } else if role.is_system {
            b.push(Block::Note(web!("srv.roles.defaultLock").into()))
        }
        let f = &self.sheet.form;
        let color = tint(&f.color).unwrap_or(BRAND);
        let name = match f.value(0) {
            "" => &role.name,
            name => name,
        };
        b.push(Block::Marked(mark(role), color, name.into()));
        b.push(Block::Row(
            web!("settings.roleName").into(),
            web!("srv.roles.nameDetail").into(),
            if locked {
                Control::Locked(0)
            } else {
                Control::Input(0, "")
            },
        ));
        b.push(Block::Own(Box::new(Colours {
            chosen: f.color.clone(),
            open: self.sheet.colour.is_some(),
            off: locked,
        })));
        let held = holders(c, &role.id);
        let named: Vec<_> = held.iter().take(3).map(|m| &*m.user.display_name).collect();
        let named = named.join(", ");
        b.push(Block::Own(Box::new(People {
            detail: if held.is_empty() {
                web!("srv.roles.nobody").into()
            } else {
                let held = people(held.len());
                language::filled(web_form!("srv.roles.holders"), &[("people", &held)])
            },
            words: match held.len() {
                0 => web!("srv.roles.giveInMembers").into(),
                n if n > 3 => language::filled(
                    web_form!("srv.roles.andMore"),
                    &[("names", &named), ("count", &(n - 3).to_string())],
                ),
                _ => named,
            },
            faces: held.iter().take(5).map(|m| m.user.id.clone()).collect(),
        })));
        b.push(Block::Section(web!("srv.roles.permissions").into()));
        for (caption, keys) in groups() {
            b.push(Block::Own(Box::new(rows::Caption(caption))));
            for key in keys {
                let (label, detail) = permission(key);
                b.push(Block::Row(
                    label.into(),
                    detail.into(),
                    Control::Switch(
                        locked || f.perms.iter().any(|p| p == key),
                        (!locked).then_some(Act::Permission(key)),
                    ),
                ))
            }
        }
        if !role.is_owner && !role.is_system {
            b.push(Block::Section(web!("srv.roles.deleteSection").into()));
            let delete = button(
                web!("settings.deleteRole"),
                Act::DeleteRole(role.id.clone()),
                Tone::Danger,
            );
            b.push(Block::Own(Box::new(Row {
                title: web!("srv.roles.deleteRow").into(),
                detail: after_delete(c, &role.id),
                ends: vec![End::Button(delete.off(self.sheet.busy()))],
                ..Row::default()
            })));
        }
    }
    pub(super) fn role_acts(&mut self, act: Act) {
        match act {
            Act::NewRole => {
                let role = Request::Role(
                    None,
                    web!("settings.newRole").into(),
                    NEW_COLOR.into(),
                    vec![],
                );
                self.sheet_send(Wait::Write, Op::Admin(role));
                self.sheet.refusal = Some(web!("settings.roleActionFailed"));
            }
            Act::Color(code) => {
                self.sheet.form.color = code.into();
                self.sheet.saved = false;
            }
            Act::OwnColor => {
                let open = Colour::open(&self.sheet.form.color);
                self.sheet.colour = self.sheet.colour.is_none().then_some(open);
            }
            _ => {}
        }
    }
    fn role_colour_at(&self, f: &Frame) -> Option<Anchor> {
        let (field, _) = f.rect(&Hit::Act(Act::OwnColor))?;
        Some(Anchor {
            field,
            window: (self.geometry.w, self.geometry.h),
            pointer: self.pointer,
        })
    }
    /// Gives the open colour card an event; the rest of the sheet sees what
    /// it leaves.
    pub(super) fn role_colour_event(&mut self, e: &Event, f: &Frame) -> bool {
        if self.sheet.colour.is_none() {
            return false;
        }
        if let Event::Move(x, y) = e {
            self.pointer = Some((*x, *y));
        }
        let Some(at) = self.role_colour_at(f) else {
            // Its swatch is gone, and the card with it.
            self.sheet.colour = None;
            return false;
        };
        let s = &mut self.sheet;
        let Some(colour) = &mut s.colour else {
            return false;
        };
        let done = colour.event(e, &at);
        if done == Tint::Changed {
            (s.form.color, s.saved) = (colour.hex(), false);
        }
        let left = done == Tint::Ignored && matches!(e, Event::Down | Event::Blur);
        if left || done == Tint::Closed {
            s.colour = None;
        }
        done != Tint::Ignored
    }
    pub(super) fn draw_role_colour(&self, s: &mut Surface, f: &Frame) {
        if let (Some(at), Some(colour)) = (self.role_colour_at(f), &self.sheet.colour) {
            let kit = self.kit(Place::Sheet, CARD);
            kit.colours(s, colour, &at, self.keyed(true));
        }
    }
}

const CAPTION: Face = Face::new(12, 600);
const COUNT: Face = Face::new(13, 550).tabular();
/// The width of the count and of what opens the role, with the 14 px before
/// each.
const COLUMNS: i32 = 14 + 64 + 14 + 32;
/// `.ss-roles-head`: what the columns are.
struct Columns;
impl Piece for Columns {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let end = at.x + at.width as i32;
        let words = [
            (at.x, web!("srv.roles.colRole")),
            (end - COLUMNS + 14, web!("srv.roles.colMembers")),
        ];
        for (x, text) in words {
            let r = Rect::new(x, at.y + 14, (end - x).max(1) as u32, 19);
            f.paint.push(Paint::Faced(r, text.into(), CAPTION, 19, DIM));
        }
        41
    }
}
/// `.ss-role-row`: a role, which opens its editor.
struct Line {
    id: String,
    name: String,
    /// What the default role is, under its name; empty for the others.
    detail: &'static str,
    color: Color,
    mark: &'static str,
    count: usize,
}
impl Line {
    /// Room for the name after the 20 px mark and 14 more.
    fn copy(width: u32) -> u32 {
        (width as i32 - 34 - COLUMNS).max(40) as u32
    }
}
impl Piece for Line {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let lines = match self.detail {
            "" => 0,
            text => rows::DETAIL.line_count(text, Self::copy(at.width)),
        };
        // 10 px over and under a name and what is under it.
        let high = 56.max(20 + (224 + 20 + 174 * lines + 5) / 10);
        let row = Rect::new(at.x - 10, at.y, at.width + 20, high);
        let act = Act::Role(self.id.clone());
        f.targets.push((row, Hit::Act(act), true));
        f.paint.push(Paint::Own(row, self));
        high
    }
    #[cfg(test)]
    fn words(&self) -> String {
        format!("{} | {} | {}", self.name, self.detail, self.count)
    }
}
impl Drawn for Line {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        rows::pressable(c, s, r, &self.id, at);
        let middle = |high: i32| r.y + (r.height as i32 - high) / 2;
        let (x, w) = (r.x + 10, Self::copy(r.width - 20));
        let copy = x + 34;
        if self.detail.is_empty() {
            icon(s, self.mark, x, middle(20), 20, self.color);
            let name = crate::shell::ellipsize_face(&self.name, rows::NAME, w);
            let y = r.y + centred(14, r.height);
            rows::NAME.draw(s, copy, y, &name, INK);
        } else {
            icon(s, "users", x, middle(20), 20, INK);
            let lines = rows::DETAIL.line_count(self.detail, w) as i32;
            let top = middle((224 + 20 + 174 * lines + 5) / 10);
            let name = crate::shell::ellipsize_face(&self.name, rows::NAME, w);
            let y = top + centred_in(14, 14 * 160, 22);
            rows::NAME.draw(s, copy, y, &name, INK);
            for (i, line) in rows::DETAIL.wrap(self.detail, w).enumerate() {
                let y = top + (244 + 174 * i as i32 + 5) / 10;
                let lead = centred_in(12, 12 * 145, 17);
                rows::DETAIL.draw(s, copy, y + lead, line, DIM);
            }
        }
        let x = r.x + r.width as i32 - 10 - COLUMNS + 14;
        icon(s, "users", x, middle(16), 16, DIM);
        let count = self.count.to_string();
        COUNT.draw(s, x + 22, r.y + centred(13, r.height), &count, BODY);
        let edit = Rect::new(x + 64 + 14, middle(32), 32, 32);
        let lit = at.hot || at.focus;
        if lit {
            s.rounded(edit, 16, OVER);
        }
        let name = if self.detail.is_empty() {
            "edit"
        } else {
            "caretR"
        };
        let ink = if lit { INK } else { DIM };
        icon(s, name, edit.x + 8, edit.y + 8, 16, ink);
    }
    fn said(&self) -> Said {
        Said {
            name: language::filled(web_form!("srv.roles.edit"), &[("name", &self.name)]),
            detail: people(self.count),
            ..Said::default()
        }
    }
}

/// Where a row's label and its control go: side by side, or the control
/// under the label where the row is narrow. `need` is the control's width.
fn halves(at: Rect, need: Option<u32>, detail: &str) -> (Rect, Rect) {
    let wide = at.width >= 400;
    let label = match need {
        _ if !wide => at.width,
        Some(need) => at.width.saturating_sub(need + 28),
        None => at.width.saturating_sub(28) * 4 / 9,
    };
    let high = 20 + 19 * wrap(detail, 13, label.max(1)).count() as u32;
    let copy = Rect::new(at.x, at.y + 16, label, high);
    let control = if wide {
        let x = at.x + label as i32 + 28;
        Rect::new(x, copy.y, at.width.saturating_sub(label + 28), high)
    } else {
        Rect::new(at.x, copy.y + high as i32 + 10, at.width, 0)
    };
    (copy, control)
}
fn labelled(f: &mut Frame, r: Rect, title: &str, detail: String) {
    let face = Face::new(14, 500);
    let r = Rect::new(r.x, r.y + centred(14, 22), r.width, r.height);
    f.paint.push(Paint::Copy(r, title.into(), detail, face));
}

/// The colours a role can have: the ones offered, its own when it is none of
/// them, and the wheel that opens the card for any other.
struct Colours {
    chosen: String,
    open: bool,
    off: bool,
}
impl Piece for Colours {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let same = |code: &str| code.eq_ignore_ascii_case(&self.chosen);
        let offered = swatches();
        let mut dots: Vec<_> = offered
            .iter()
            .map(|(code, name)| {
                let dot = Dot {
                    color: tint(code),
                    name: (*name).into(),
                    chosen: same(code),
                    ..Dot::default()
                };
                (Some(Act::Color(code)), dot)
            })
            .collect();
        if !offered.iter().any(|o| same(o.0)) {
            let own = Dot {
                color: tint(&self.chosen).or(Some(BRAND)),
                name: self.chosen.clone(),
                chosen: true,
                ..Dot::default()
            };
            dots.push((None, own));
        }
        let wheel = Dot {
            name: web!("srv.roles.customColor").into(),
            open: self.open,
            detail: self.chosen.clone(),
            ..Dot::default()
        };
        dots.push((Some(Act::OwnColor), wheel));
        let side = if f.touch { 36 } else { 26 };
        let need = dots.len() as u32 * (side + 8) - 8;
        let detail = web!("srv.roles.colorDetail");
        let (copy, control) = halves(at, Some(need), detail);
        labelled(f, copy, web!("srv.roles.color"), detail.into());
        let across = ((control.width + 8) / (side + 8)).max(1) as usize;
        let rows = dots.len().div_ceil(across) as u32;
        let tall = rows * (side + 8) - 8;
        let top = control.y + (control.height.saturating_sub(tall) / 2) as i32;
        for (i, (act, dot)) in dots.into_iter().enumerate() {
            let step = (side + 8) as i32;
            let (row, column) = ((i / across) as i32, (i % across) as i32);
            let r = Rect::new(control.x + column * step, top + row * step, side, side);
            if let Some(act) = act.filter(|_| !self.off) {
                f.targets.push((r, Hit::Act(act), true));
            }
            f.paint.push(Paint::Own(r, Box::new(dot)));
        }
        let foot = (top + tall as i32).max(copy.y + copy.height as i32);
        (foot + 16 - at.y) as u32
    }
}
#[derive(Default)]
struct Dot {
    /// None for the wheel.
    color: Option<Color>,
    name: String,
    detail: String,
    chosen: bool,
    open: bool,
}
impl Drawn for Dot {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        let kit = c.kit(Place::Sheet, CARD);
        match self.color {
            Some(color) => kit.swatch(s, r, color, self.chosen, at),
            None => kit.wheel(s, r, at),
        }
    }
    fn said(&self) -> Said {
        let wheel = self.color.is_none();
        Said {
            name: self.name.clone(),
            detail: self.detail.clone(),
            open: wheel.then_some(self.open),
            chosen: (!wheel).then_some(self.chosen),
            ..Said::default()
        }
    }
}

/// `.ss-people`: who has the role, by face and name.
struct People {
    detail: String,
    words: String,
    faces: Vec<String>,
}
impl Piece for People {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let (copy, control) = halves(at, None, &self.detail);
        labelled(f, copy, web!("srv.roles.people"), self.detail);
        let faces = self.faces.len() as u32;
        // 32 px each, 8 of them under the one before, and 10 px after.
        let stack = if faces == 0 { 0 } else { faces * 24 + 8 + 10 };
        let room = control.width.saturating_sub(stack).max(60);
        let face = Face::regular(13);
        let words = 21 * face.line_count(&self.words, room);
        let tall = words.max(40);
        let r = Rect::new(control.x, control.y, stack, tall);
        f.paint.push(Paint::Own(r, Box::new(Faces(self.faces))));
        let y = control.y + (tall - words) as i32 / 2;
        let r = Rect::new(control.x + stack as i32, y, room, words);
        f.paint.push(Paint::Faced(r, self.words, face, 21, BODY));
        let foot = (control.y + tall as i32).max(copy.y + copy.height as i32);
        (foot + 16 - at.y) as u32
    }
    #[cfg(test)]
    fn words(&self) -> String {
        format!("{} | {}", self.detail, self.words)
    }
}
struct Faces(Vec<String>);
impl Drawn for Faces {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        for (i, id) in self.0.iter().enumerate() {
            let (x, y) = (r.x + i as i32 * 24, r.y + (r.height as i32 - 32) / 2);
            s.rounded(Rect::new(x - 2, y - 2, 36, 36), 18, CARD);
            c.bare_face(s, Rect::new(x, y, 32, 32), id, true);
        }
    }
}

/// The web's permission groups, in its order.
fn groups() -> [(&'static str, &'static [&'static str]); 7] {
    [
        (
            web!("srv.roles.groupServer"),
            &["manageServer", "manageChannels", "viewChannel"],
        ),
        (
            web!("srv.roles.groupPeople"),
            &["manageRoles", "manageMembers", "createInvite"],
        ),
        (
            web!("srv.roles.groupModeration"),
            &[
                "manageMessages",
                "moderateMembers",
                "manageBans",
                "viewAuditLog",
            ],
        ),
        (
            web!("srv.roles.groupText"),
            &[
                "sendMessages",
                "attachFiles",
                "addReactions",
                "mentionEveryone",
            ],
        ),
        (web!("srv.roles.groupVoice"), &["connect"]),
        (
            web!("srv.roles.groupEvents"),
            &["createEvents", "manageEvents"],
        ),
        (web!("srv.roles.groupAdvanced"), &["administrator"]),
    ]
}
pub(super) fn permission(key: &str) -> (&'static str, &'static str) {
    match key {
        "manageServer" => (
            web!("settings.permission.manageServer"),
            web!("srv.perm.manageServer"),
        ),
        "manageChannels" => (
            web!("settings.permission.manageChannels"),
            web!("srv.perm.manageChannels"),
        ),
        "viewChannel" => (
            web!("settings.permission.viewChannel"),
            web!("srv.perm.viewChannel"),
        ),
        "manageRoles" => (
            web!("settings.permission.manageRoles"),
            web!("srv.perm.manageRoles"),
        ),
        "manageMembers" => (
            web!("settings.permission.manageMembers"),
            web!("srv.perm.manageMembers"),
        ),
        "createInvite" => (
            web!("settings.permission.createInvite"),
            web!("srv.perm.createInvite"),
        ),
        "manageMessages" => (
            web!("settings.permission.manageMessages"),
            web!("srv.perm.manageMessages"),
        ),
        "moderateMembers" => (
            web!("settings.permission.moderateMembers"),
            web!("srv.perm.moderateMembers"),
        ),
        "manageBans" => (
            web!("settings.permission.manageBans"),
            web!("srv.perm.manageBans"),
        ),
        "viewAuditLog" => (
            web!("settings.permission.viewAuditLog"),
            web!("srv.perm.viewAuditLog"),
        ),
        "sendMessages" => (
            web!("settings.permission.sendMessages"),
            web!("srv.perm.sendMessages"),
        ),
        "attachFiles" => (
            web!("settings.permission.attachFiles"),
            web!("srv.perm.attachFiles"),
        ),
        "addReactions" => (
            web!("settings.permission.addReactions"),
            web!("srv.perm.addReactions"),
        ),
        "mentionEveryone" => (
            web!("settings.permission.mentionEveryone"),
            web!("srv.perm.mentionEveryone"),
        ),
        "connect" => (
            web!("settings.permission.connect"),
            web!("srv.perm.connect"),
        ),
        "createEvents" => (
            web!("settings.permission.createEvents"),
            web!("srv.perm.createEvents"),
        ),
        "manageEvents" => (
            web!("settings.permission.manageEvents"),
            web!("srv.perm.manageEvents"),
        ),
        _ => (
            web!("settings.permission.administrator"),
            web!("srv.perm.administrator"),
        ),
    }
}
/// A permission by its name in the app's language, or as the server calls it
/// when this client does not know it.
pub(super) fn permission_name(key: &str) -> &str {
    let known = groups().iter().any(|(_, keys)| keys.contains(&key));
    if known { permission(key).0 } else { key }
}

#[cfg(test)]
mod tests;
