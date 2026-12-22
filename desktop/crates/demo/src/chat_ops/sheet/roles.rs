//! The server's roles, the web's `RolesPane`: the default one on its own,
//! then the others with how many hold them, and the editor a role opens to
//! in place of the list. What each permission is called is here too.
use super::frame::{Frame, Paint};
use super::panes::{Block, Control, Tone, button, tint};
use super::piece::{Drawn, Piece, Said};
use super::rows::{self, End, Row};
use super::*;
use crate::appearance::rows::{SMALL, TITLE, Words, px, snap};
use crate::controls::{Anchor, Colour, Place, State, Tint};
use stellarr_client::chat_ops::{admin::Role, moderation::Member};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::FAST;
use stellarr_ui::text::Face;

/// A role made here starts with this colour and no permissions.
const NEW_COLOR: &str = "#8b7cf6";
/// `ACCENT_SWATCHES`: the colours offered beside one's own, and their names.
fn swatches() -> [(&'static str, &'static str); 9] {
    [
        ("#6f65d1", web!("theme.accent.indigo")),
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
    let row = |r: &Role, detail: &'static str, first: bool| {
        Block::Own(Box::new(Line {
            id: r.id.clone(),
            name: r.name.clone(),
            detail,
            first,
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
        b.push(row(r, web!("srv.roles.defaultDetail"), true));
    }
    let others: Vec<_> = c.roles.iter().filter(|r| !fallback(r)).collect();
    let title = web!("server.roles");
    b.push(Block::Counted(title.into(), others.len().to_string()));
    b.push(Block::Own(Box::new(Columns)));
    b.extend(others.iter().enumerate().map(|(i, r)| row(r, "", i == 0)));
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
            b.push(Block::Lock(web!("srv.roles.ownerLock").into()))
        } else if role.is_system {
            b.push(Block::Lock(web!("srv.roles.defaultLock").into()))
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
        b.push(Block::Row(
            web!("srv.roles.color").into(),
            web!("srv.roles.colorDetail").into(),
            Control::Colours(self.role_colours(locked)),
        ));
        let held = holders(c, &role.id);
        let named: Vec<_> = held.iter().take(3).map(|m| &*m.user.display_name).collect();
        let named = named.join(", ");
        let detail = if held.is_empty() {
            web!("srv.roles.nobody").into()
        } else {
            let held = people(held.len());
            language::filled(web_form!("srv.roles.holders"), &[("people", &held)])
        };
        let words = match held.len() {
            0 => web!("srv.roles.giveInMembers").into(),
            n if n > 3 => language::filled(
                web_form!("srv.roles.andMore"),
                &[("names", &named), ("count", &(n - 3).to_string())],
            ),
            _ => named,
        };
        let faces = held.iter().take(5).map(|m| m.user.id.clone()).collect();
        b.push(Block::Row(
            web!("srv.roles.people").into(),
            detail,
            Control::People(Stack(faces), words),
        ));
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
    /// The colours offered, the role's own when it is none of them, and the
    /// wheel that opens the card for any other. A locked role takes none.
    fn role_colours(&self, locked: bool) -> Vec<(Option<Act>, Dot)> {
        let chosen = &self.sheet.form.color;
        let same = |code: &str| code.eq_ignore_ascii_case(chosen);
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
                color: tint(chosen).or(Some(BRAND)),
                name: chosen.clone(),
                chosen: true,
                ..Dot::default()
            };
            dots.push((None, own));
        }
        let wheel = Dot {
            name: web!("srv.roles.customColor").into(),
            open: self.sheet.colour.is_some(),
            detail: chosen.clone(),
            ..Dot::default()
        };
        dots.push((Some(Act::OwnColor), wheel));
        if locked {
            dots.iter_mut().for_each(|(act, _)| *act = None);
        }
        dots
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
    /// Whether a colour's code is typed on the open card.
    pub(crate) fn role_colour_typing(&self) -> bool {
        self.sheet.open && self.sheet.colour.as_ref().is_some_and(Colour::typing)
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
            kit.colours(s, colour, &at, self.keyed(true), |s| self.caret_lit(s));
        }
    }
}

const CAPTION: Words = Words::new(12, 600, 160, DIM);
/// `.ss-role-count`: the line its number is on, and its face.
const HELD: Words = Words::new(13, 550, 160, BODY);
const COUNT: Face = Face::new(13, 550).tabular();
/// The width of the count and of what opens the role, which is as wide as
/// `edit`, with the 14 px before each.
const fn columns(edit: u32) -> i32 {
    14 + 64 + 14 + edit as i32
}
/// `.ss-role-edit`, larger for a finger. The head over it stays as it is.
fn edit_side(touch: bool) -> u32 {
    if touch { 44 } else { EDIT }
}
const EDIT: u32 = 32;
/// `.ss-roles-head`: what the columns are.
struct Columns;
impl Piece for Columns {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let end = at.x + at.width as i32;
        let words = [
            (at.x, web!("srv.roles.colRole")),
            (end - columns(EDIT) + 14, web!("srv.roles.colMembers")),
        ];
        let from = px(at.y) + f.rest;
        for (x, text) in words {
            let room = (end - x).max(1) as u32;
            form::say(f, (x, from + px(14), room), CAPTION, text.into());
        }
        // The line under it is its own, and the first role has none.
        let under = from + px(14) + CAPTION.line() + px(8);
        f.paint
            .push(Paint::Rule(Rect::new(at.x, snap(under), at.width, 1)));
        let high = snap(under + px(1)) - at.y;
        f.spare = under + px(1) - from - px(high);
        high as u32
    }
    fn begins(&self) -> bool {
        true
    }
}
/// `.ss-role-row`: a role, which opens its editor.
struct Line {
    id: String,
    name: String,
    /// What the default role is, under its name; empty for the others.
    detail: &'static str,
    /// Nothing parts it from what is over it.
    first: bool,
    color: Color,
    mark: &'static str,
    count: usize,
}
impl Line {
    /// Room for the name after the 20 px mark and 14 more.
    fn copy(width: u32, touch: bool) -> u32 {
        (width as i32 - 34 - columns(edit_side(touch))).max(40) as u32
    }
    /// How tall the name and what is under it are, in 64ths of a pixel.
    fn tall(&self, room: u32) -> i32 {
        let under = match self.detail {
            "" => 0,
            text => px(2) + SMALL.tall(text, room),
        };
        TITLE.line() + under
    }
}
impl Piece for Line {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let copy = self.tall(Self::copy(at.width, f.touch));
        // 10 px over and under what is in it, and the line over it, which is
        // a pixel of the row and pushes the rest down by half of that.
        let line = px(i32::from(!self.first));
        let inner = copy.max(px(edit_side(f.touch) as i32));
        let tall = px(56).max(line + px(20) + inner);
        let from = px(at.y) + f.rest;
        let row = form::boxed(at.x - 10, from, at.width + 20, tall);
        f.targets
            .push((row, Hit::Act(Act::Role(self.id.clone())), true));
        f.paint.push(Paint::Own(
            row,
            Box::new(Laid {
                line: *self,
                middle: from + (tall + line) / 2,
            }),
        ));
        f.spare = tall - px(row.height as i32);
        row.height
    }
    #[cfg(test)]
    fn words(&self) -> String {
        format!("{} | {} | {}", self.name, self.detail, self.count)
    }
}
/// A role in its row, whose parts stand round `middle`, in 64ths of a pixel.
struct Laid {
    line: Line,
    middle: i32,
}
impl Drawn for Laid {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        let line = &self.line;
        rows::pressable(c, s, r, &line.id, at);
        if !line.first {
            // The line over it is the row's own border, so past the card's
            // rows it goes round the row's corners.
            let edge = c.appearance.tones.line_subtle;
            for x in [r.x, r.x + r.width as i32 - 10] {
                s.with_clip(Rect::new(x, r.y, 10, 6), |s| s.border(r, 10, 1, edge));
            }
        }
        let exact = |high: i32| self.middle - high / 2;
        let middle = |high: i32| snap(exact(px(high)));
        let side = edit_side(c.shell.coarse);
        let (x, w) = (r.x + 10, Line::copy(r.width - 20, c.shell.coarse));
        let copy = x + 34;
        let name = crate::shell::ellipsize_face(&line.name, rows::NAME, w);
        let alone = line.detail.is_empty();
        let (mark, ink) = if alone {
            (line.mark, line.color)
        } else {
            ("users", INK)
        };
        icon(s, mark, x, middle(20), 20, ink);
        let top = exact(line.tall(w));
        rows::NAME.draw(s, copy, TITLE.at(top), &name, INK);
        if !alone {
            for (y, words) in SMALL.lines(line.detail, top + TITLE.line() + px(2), w) {
                rows::DETAIL.draw(s, copy, y, words, DIM);
            }
        }
        let x = r.x + r.width as i32 - 10 - columns(side) + 14;
        icon(s, "users", x, middle(16), 16, DIM);
        let count = line.count.to_string();
        COUNT.draw(s, x + 22, HELD.at(exact(HELD.line())), &count, BODY);
        let edit = Rect::new(x + 64 + 14, middle(side as i32), side, side);
        let (back, ink) = if at.hot || at.focus {
            (OVER, INK)
        } else {
            (Color::default(), DIM)
        };
        let back = s.ease("sheet.role.edit", &line.id, back, FAST);
        let ink = s.ease("sheet.role.edit.ink", &line.id, ink, FAST);
        s.rounded(edit, side / 2, back);
        let name = if alone { "edit" } else { "caretR" };
        let inset = (side as i32 - 16) / 2;
        icon(s, name, edit.x + inset, edit.y + inset, 16, ink);
    }
    fn said(&self) -> Said {
        let Line { name, count, .. } = &self.line;
        Said {
            name: language::filled(web_form!("srv.roles.edit"), &[("name", name)]),
            detail: people(*count),
            ..Said::default()
        }
    }
}

/// One of the colours a role can have, or the wheel for any other.
#[derive(Default)]
pub(super) struct Dot {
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

/// `.ss-stack`: the faces of who has the role, each 8 px over the last.
pub(super) struct Stack(pub Vec<String>);
impl Stack {
    pub const HIGH: u32 = 32;
    pub fn width(&self) -> u32 {
        match self.0.len() as u32 {
            0 => 0,
            n => n * 24 + 8,
        }
    }
}
impl Drawn for Stack {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        for (i, id) in self.0.iter().enumerate() {
            let face = Rect::new(r.x + i as i32 * 24, r.y, 32, 32);
            s.rounded(Rect::new(face.x - 2, face.y - 2, 36, 36), 18, CARD);
            c.bare_face(s, face, id, true);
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
/// The caption a permission stands under.
pub(super) fn permission_group(key: &str) -> Option<&'static str> {
    let mut all = groups().into_iter();
    all.find_map(|(caption, keys)| keys.contains(&key).then_some(caption))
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
