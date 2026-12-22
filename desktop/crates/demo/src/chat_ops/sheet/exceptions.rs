//! What each role may do in one channel or category other than on the whole
//! server, the web's `PermissionOverrideEditor`: the roles with what is
//! allowed and denied to them, and under them the editor of the open one.
use super::form::boxed;
use super::frame::{Frame, Paint, mix};
use super::panes::{Block, Button, Tone, button, tint};
use super::piece::{Drawn, Piece, Said};
use super::prose::Prose;
use super::roles::permission;
use super::rows::NAME;
use super::*;
use crate::appearance::rows::{SENTENCE, Words, px, snap};
use crate::controls::{self, State};
use stellarr_client::chat_ops::admin::Role;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::FAST;
use stellarr_ui::text::{Face, centred};

/// What a channel or section can allow or deny, in the web's order. Server
/// wide powers have no exceptions.
pub(super) const OVERRIDABLE: [&str; 15] = [
    "viewChannel",
    "manageServer",
    "manageChannels",
    "manageRoles",
    "manageMembers",
    "manageMessages",
    "moderateMembers",
    "manageBans",
    "viewAuditLog",
    "sendMessages",
    "attachFiles",
    "addReactions",
    "mentionEveryone",
    "connect",
    "createInvite",
];

pub(super) fn role_rule<'a>(rules: &'a [Rule], id: &str) -> Option<&'a Rule> {
    rules
        .iter()
        .find(|r| matches!(&r.subject, Subject::Role { role_id } if role_id == id))
}

impl ChatScene {
    pub(super) fn exceptions_pane(&self, b: &mut Vec<Block>) {
        let s = &self.sheet;
        let title = web!("channel.channelPermissions");
        let Some((roles, rules)) = &s.rules else {
            return s.unread(title, b);
        };
        let section = matches!(s.scope, Scope::Section(_));
        let manages = self.can("manageRoles");
        let link = |size| {
            button(
                web!("channel.openServerRoles"),
                Act::ServerRoles,
                Tone::Plain,
            )
            .icon("shield", size)
        };
        // A channel has the way to the roles beside its heading, a category
        // under the list.
        b.push(if manages && !section {
            Block::Headed(title.into(), link(14))
        } else {
            Block::Section(title.into())
        });
        let mut notes = Prose::default().note(if section {
            web!("section.permissionsDetailText")
        } else {
            web!("channel.permissionsDetailText")
        });
        if roles.is_empty() {
            notes = notes.note(web!("channel.noRoles"));
        } else if !manages {
            notes = notes.note(web!("settings.permissionOverridesUnsupported"));
        }
        b.push(Block::Own(Box::new(notes)));
        let open = s.role.as_deref().filter(|_| manages);
        for (i, r) in roles.iter().enumerate() {
            let rule = role_rule(rules, &r.id);
            let on = open == Some(r.id.as_str());
            let label = if on {
                web!("common.close")
            } else {
                web!("settings.permission.edit")
            };
            let edit = button(label, Act::Role(r.id.clone()), Tone::Plain);
            let said = web_form!("settings.permission.editForRole");
            b.push(Block::Own(Box::new(Line {
                name: r.name.clone(),
                color: tint(&r.color).unwrap_or(BRAND),
                allowed: rule.map_or(0, |r| r.allow.len()),
                denied: rule.map_or(0, |r| r.deny.len()),
                on,
                first: i == 0,
                button: edit
                    .said(language::filled(said, &[("name", &r.name)]))
                    .off(!manages),
            })));
        }
        if let Some(role) = roles.iter().find(|r| Some(r.id.as_str()) == open) {
            self.exceptions_of(role, b);
        }
        if manages && section {
            b.push(Block::Own(Box::new(Below(link(15)))));
        } else {
            b.push(Block::Own(Box::new(End)));
        }
    }
    fn exceptions_of(&self, role: &Role, b: &mut Vec<Block>) {
        let s = &self.sheet;
        b.push(Block::Own(Box::new(Head(language::filled(
            web_form!("settings.permission.forRole"),
            &[("name", &role.name)],
        )))));
        for key in OVERRIDABLE {
            let held = |list: &[String]| list.iter().any(|p| p == key);
            b.push(Block::Own(Box::new(Grants {
                key,
                grant: if held(&s.form.deny) {
                    2
                } else {
                    u8::from(held(&s.form.perms))
                },
            })));
        }
        let saving = s.waiting(Wait::Save);
        let off = !s.dirty() || s.busy();
        let save = if saving {
            web!("common.saving")
        } else {
            web!("settings.save")
        };
        b.push(Block::Own(Box::new(Foot {
            why: if !s.error.is_empty() {
                s.error.clone()
            } else if s.blocked && s.dirty() {
                web!("settings.unsaved.blockedDetail").into()
            } else {
                String::new()
            },
            buttons: [
                button(web!("common.cancel"), Act::DropGrants, Tone::Plain).off(off),
                button(save, Act::SaveGrants, Tone::Primary)
                    .icon("tick", 15)
                    .off(off),
            ],
        })));
    }
    /// Opens a role's exceptions as they are saved, or closes them. What was
    /// changed and not saved goes, as on the web.
    pub(super) fn open_exceptions(&mut self, id: String) {
        if !self.can("manageRoles") {
            return;
        }
        let s = &mut self.sheet;
        s.role = (s.role.as_ref() != Some(&id)).then_some(id);
        s.error.clear();
        (s.saved, s.blocked) = (false, false);
        self.load_form();
    }
    /// Brings the buttons that save or drop the exceptions into view, for
    /// somebody who leaves with some unsaved.
    pub(super) fn show_exceptions_foot(&mut self) {
        let f = self.sheet_frame();
        let save = Hit::Act(Act::SaveGrants);
        if let Some((r, scrolls)) = f.rect(&save) {
            let focus = self.sheet.focus.clone();
            self.reach_sheet_stop(&f, r, save, scrolls);
            self.sheet.focus = focus;
        }
    }
}

/// `.perm-role`: a role and what is allowed and denied to it here.
struct Line {
    name: String,
    color: Color,
    allowed: usize,
    denied: usize,
    on: bool,
    first: bool,
    button: Button,
}
/// `.int-txt b`: a role's name.
const ROLE: Words = Words::new(14, 550, 130, INK);
/// `.perm-tag`: its line, which 1 px is over and under, and its face.
const TAGS: Words = Words::new(11, 600, 160, INK);
const TAG: Face = Face::new(11, 600).tabular();
const DETAIL: Face = Face::regular(13);
impl Line {
    /// How many are allowed and denied, each with whether it is a denial.
    fn tags(&self) -> Vec<(String, bool)> {
        let tag = |n: usize, form: &str, no: bool| {
            (n > 0).then(|| (language::filled(form, &[("count", &n.to_string())]), no))
        };
        let tags = [
            tag(
                self.allowed,
                web_form!("settings.permission.allowCount"),
                false,
            ),
            tag(
                self.denied,
                web_form!("settings.permission.denyCount"),
                true,
            ),
        ];
        tags.into_iter().flatten().collect()
    }
}
impl Line {
    /// How tall the name and what is changed are in `room`, 4 px apart.
    fn copy(&self, room: u32) -> i32 {
        let under = if self.tags().is_empty() {
            SENTENCE.tall(web!("settings.permission.inheritsAll"), room)
        } else {
            px(2) + TAGS.line()
        };
        ROLE.tall(&self.name, room) + px(4) + under
    }
}
impl Piece for Line {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        if !self.first {
            f.paint
                .push(Paint::Rule(Rect::new(at.x, at.y, at.width, 1)));
        }
        let b = self.button.clone();
        let (w, h) = f.button(&b);
        // `.int-row`: the 38 px mark, the words and the button, 14 px apart
        // with as much over and under them and 2 px beside.
        let x = at.x + 2 + 38 + 14;
        let end = at.x + at.width as i32 - 2 - w as i32;
        let room = (end - 14 - x).max(1) as u32;
        let copy = self.copy(room);
        let high = copy.max(px(38));
        let top = px(at.y + i32::from(!self.first) + 14) + f.rest;
        let middle = |tall: i32| top + (high - tall) / 2;
        let foot = top + high + px(14);
        let row = Rect::new(at.x, at.y, at.width, (snap(foot) - at.y) as u32);
        let r = Rect::new(end, snap(middle(px(h as i32))), w, h);
        f.targets.push((r, Hit::Act(b.act.clone()), true));
        f.paint.push(Paint::Own(
            row,
            Box::new(Placed {
                mark: snap(middle(px(38))),
                copy: (x, middle(copy), room),
                line: *self,
            }),
        ));
        f.paint.push(Paint::Button(r, b));
        f.spare = foot - f.rest - px(at.y) - px(row.height as i32);
        row.height
    }
    fn ruled(&self) -> bool {
        false
    }
    #[cfg(test)]
    fn words(&self) -> String {
        let tags: Vec<_> = self.tags().into_iter().map(|t| t.0).collect();
        let button = &self.button.label;
        format!("{} | {} | {button}", self.name, tags.join(" "))
    }
}
/// A role laid out: where its mark begins, and the left end, the top in
/// 64ths of a pixel and the width of its words.
struct Placed {
    line: Line,
    mark: i32,
    copy: (i32, i32, u32),
}
impl Drawn for Placed {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        let (line, (x, mut y, room)) = (&self.line, self.copy);
        if line.on {
            s.fill(r, OVER);
            s.fill(Rect::new(r.x, r.y, 2, r.height), BRAND);
        }
        // `.int-mark`: 38 px at 12, a fifth of it the role's colour.
        let mark = Rect::new(r.x + 2, self.mark, 38, 38);
        s.rounded(mark, 12, mix(c.appearance.colors[10], line.color, 20));
        icon(s, "shield", mark.x + 10, mark.y + 10, 17, line.color);
        for (y, words) in ROLE.lines(&line.name, y, room) {
            ROLE.face().draw(s, x, y, words, line.color);
        }
        y += ROLE.tall(&line.name, room) + px(4);
        let tags = line.tags();
        if tags.is_empty() {
            let text = web!("settings.permission.inheritsAll");
            for (y, words) in SENTENCE.lines(text, y, room) {
                SENTENCE.face().draw(s, x, y, words, DIM);
            }
        }
        let mut x = x;
        for (text, no) in tags {
            let pill = boxed(x, y, TAG.width(&text) + 14, px(2) + TAGS.line());
            let (ground, ink) = if no {
                (c.appearance.tones.danger_soft, RED)
            } else {
                let live = c.appearance.colors[9];
                (Color::rgba(live.r, live.g, live.b, 46), MINT)
            };
            s.rounded(pill, 10, ground);
            TAG.draw(s, x + 7, TAGS.at(y + px(1)), &text, ink);
            x += pill.width as i32 + 6;
        }
    }
    fn said(&self) -> Said {
        let tags: Vec<_> = self.line.tags().into_iter().map(|t| t.0).collect();
        Said {
            name: self.line.name.clone(),
            detail: if tags.is_empty() {
                web!("settings.permission.inheritsAll").into()
            } else {
                tags.join(", ")
            },
            ..Said::default()
        }
    }
}

/// `.perm-editor-head`: whose exceptions these are and what they mean.
struct Head(String);
const TITLE: Face = Face::new(14, 600);
const LEGEND: Face = Face::regular(12);
impl Piece for Head {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let line = Rect::new(at.x, at.y + 14, at.width, 1);
        f.paint.push(Paint::Rule(line));
        let y = at.y + 29;
        let legend = web!("settings.permission.legend");
        let (title, side) = if f.narrow() {
            (at.width, 0)
        } else {
            // The two share the line as far as each needs it.
            let (a, b) = (TITLE.width(&self.0) + 1, LEGEND.width(legend) + 1);
            let room = at.width.saturating_sub(16).max(2);
            let title = if a + b <= room { a } else { a.min(room / 2) };
            (title, room - title)
        };
        let high = 22 * TITLE.line_count(&self.0, title);
        f.paint.push(Paint::Faced(
            Rect::new(at.x, y, title, high),
            self.0,
            TITLE,
            22,
            INK,
        ));
        if side == 0 {
            let under = 19 * LEGEND.line_count(legend, at.width);
            let r = Rect::new(at.x, y + high as i32 + 4, at.width, under);
            f.paint
                .push(Paint::Faced(r, legend.into(), LEGEND, 19, DIM));
            return 29 + high + 4 + under + 8;
        }
        // Set to the right, on the title's baseline.
        let lines: Vec<_> = LEGEND.wrap(legend, side).map(str::to_owned).collect();
        let under = 2 + 19 * lines.len() as u32;
        for (i, text) in lines.into_iter().enumerate() {
            let w = LEGEND.width(&text);
            let x = at.x + at.width as i32 - w as i32;
            let r = Rect::new(x, y + 2 + 19 * i as i32, w, 19);
            f.paint.push(Paint::Faced(r, text, LEGEND, 19, DIM));
        }
        29 + high.max(under) + 8
    }
    fn ruled(&self) -> bool {
        false
    }
    #[cfg(test)]
    fn words(&self) -> String {
        self.0.clone()
    }
}

/// `.perm-row`: one permission as the role has it, allowed or denied.
struct Grants {
    key: &'static str,
    grant: u8,
}
/// The wash of a row that is pointed at.
struct Wash(&'static str);
impl Drawn for Wash {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        let over = c.appearance.colors[10];
        let lit = if c.sheet_points_at(r) { 255 } else { 0 };
        let wash = Color::rgba(over.r, over.g, over.b, lit);
        let wash = s.ease("sheet.grant", self.0, wash, FAST);
        s.rounded(r, 10, wash);
    }
}
impl Piece for Grants {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let (label, _) = permission(self.key);
        let inner = at.width.saturating_sub(20);
        let (high, track, room) = if f.full {
            let track = Rect::new(at.x + 10, at.y + 40, inner, 50);
            (100, track, inner)
        } else {
            let tall = if f.touch { 50 } else { 32 };
            let track = Rect::new(at.x + at.width as i32 - 10 - 228, at.y + 5, 228, tall);
            (tall + 10, track, inner.saturating_sub(228 + 16))
        };
        let row = Rect::new(at.x, at.y, at.width, high);
        f.paint.push(Paint::Own(row, Box::new(Wash(self.key))));
        let name = Rect::new(
            at.x + 10,
            at.y + if f.full { 10 } else { 0 } + centred(14, if f.full { 22 } else { high }),
            room,
            22,
        );
        let label = crate::shell::ellipsize_face(label, NAME, room);
        f.paint.push(Paint::Copy(name, label, String::new(), NAME));
        f.paint.push(Paint::Track(track));
        let labels = [
            web!("settings.permission.inherit"),
            web!("settings.permission.allow"),
            web!("settings.permission.deny"),
        ];
        for (n, (r, label)) in (0u8..).zip(controls::cells(track, 3).zip(labels)) {
            f.paint
                .push(Paint::Segment(r, label.into(), n, self.grant == n));
            f.targets.push((r, Hit::Act(Act::Grant(self.key, n)), true));
        }
        high + 2
    }
    fn ruled(&self) -> bool {
        false
    }
}

/// `.perm-editor-foot`: why nothing was saved, and the two ways on.
struct Foot {
    why: String,
    buttons: [Button; 2],
}
impl Piece for Foot {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        // The last row's gap is part of the 14 px over it.
        let y = at.y + 12;
        let [cancel, save] = self.buttons.each_ref().map(|b| f.button(b));
        let tall = cancel.1;
        let mut x = at.x + at.width as i32 - (cancel.0 + 8 + save.0) as i32;
        let mut high = tall;
        if !self.why.is_empty() {
            let beside = (x - 8 - at.x).max(60) as u32;
            let lines = 19 * DETAIL.line_count(&self.why, beside);
            high = high.max(lines);
            let top = y + (high as i32 - lines as i32) / 2;
            let r = Rect::new(at.x, top, beside, lines);
            f.paint.push(Paint::Faced(r, self.why, DETAIL, 19, RED));
        }
        let top = y + (high as i32 - tall as i32) / 2;
        for (b, (w, _)) in self.buttons.into_iter().zip([cancel, save]) {
            let r = Rect::new(x, top, w, tall);
            f.targets.push((r, Hit::Act(b.act.clone()), true));
            f.paint.push(Paint::Button(r, b));
            x += w as i32 + 8;
        }
        12 + high
    }
    fn ruled(&self) -> bool {
        false
    }
    #[cfg(test)]
    fn words(&self) -> String {
        self.why.clone()
    }
}

/// A button under the list, at its start, that ends the card.
struct Below(Button);
impl Piece for Below {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let (w, h) = f.button(&self.0);
        let r = Rect::new(at.x, at.y + 14, w.min(at.width), h);
        f.targets.push((r, Hit::Act(self.0.act.clone()), true));
        f.paint.push(Paint::Button(r, self.0));
        14 + h + 20
    }
    fn ruled(&self) -> bool {
        false
    }
}
/// What the card leaves under its last row.
struct End;
impl Piece for End {
    fn place(self: Box<Self>, _: &mut Frame, _: Rect) -> u32 {
        20
    }
    fn ruled(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests;
