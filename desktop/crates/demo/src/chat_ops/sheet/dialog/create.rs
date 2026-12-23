//! Creating a server: its name, its first channels and who may join, in
//! three short steps, and the link to it once it is made. Beside the form a
//! preview shows the server where it will live. After the web's
//! `ServerCreateModal`; what the steps hold and send is `making`'s.
use super::*;
use crate::chat_ops::card::{Area, Deed, Glyph, Tile, end, initials, rest_of};
use crate::chat_ops::sheet::making::{ABOUT, By, Link, NAME, TEXT, VOICE};
use stellarr_ui::motion::Calm;

const SMALL: Face = Face::regular(13);
/// The labels, 13/550.
const LABEL: Face = Face::new(13, 550);
const BOLD: Face = Face::new(14, 550);
/// `.title`.
const fn title_in(size: u32) -> Face {
    Face::new(size, 650).tracking(-10)
}
/// The rail's own tiles the preview shows above the new one.
const TILES: usize = 4;
/// `.miniTile`.
const RAIL: Tile = Tile {
    radius: 13,
    fill: ROOM,
    ink: BODY,
    face: Face::new(13, 700),
};
const NEW: Tile = Tile {
    fill: BRAND,
    ink: ON_BRAND,
    ..RAIL
};
/// The account screens' `ServerTile`, on the card a link opens.
const LARGE: Tile = Tile {
    radius: 15,
    fill: SOFT,
    ink: INK,
    face: Face::new(16, 700).tracking(10),
};

impl ChatScene {
    pub(super) fn create_dialog(&self) -> Card<Hit> {
        let m = &self.sheet.making;
        let fit = Fit::within(self, 900, 48);
        let at = fit.card(620.min(fit.most()));
        let (full, edge) = (fit.full, fit.edge());
        let side = if full { 0 } else { 380 };
        let (aside, top, low) = if full { (16, 12, 16) } else { (32, 26, 24) };
        let x = at.x + edge + aside;
        let w = (at.width - 2 * edge as u32).saturating_sub(side + 2 * aside as u32);
        let mut p = Pen::new(x, at.y + edge + top, w);
        self.making_head(&mut p, full);

        let answers = self.making_answers();
        let high = if full {
            44
        } else {
            fit.screen.button(40) as i32
        };
        let tall = if full {
            answers.len() as i32 * (high + 8) - 8
        } else {
            high
        };
        let first = foot(at) - edge - low - tall;
        let until = first - if full { 16 } else { 20 };
        // The step scrolls when the window is short, and reaches 4 px out to
        // keep its fields' glow.
        let view = Rect::new(x - 4, p.top(), w + 8, (until - p.top()).max(0) as u32);
        let mut step = Pen::new(x, view.y, w);
        let max = self.dialog_list(&mut step, view, |p| match m.step {
            _ if m.made.is_some() => self.making_done(p, full),
            1 => self.making_name(p, full),
            2 => self.making_channels(p, full),
            _ => self.making_access(p, full),
        });
        let name = match &m.made {
            Some(_) => "made".into(),
            None => format!("step {}", m.step),
        };
        let pieces = std::mem::take(&mut step.pieces);
        p.pieces
            .push(Piece::Group(view, Stir::Rise(name, Calm::None), pieces));
        p.add(step);

        // On a phone they stand one over another, the harmless one nearest
        // the thumb; elsewhere the way back stands alone at the left.
        let count = answers.len();
        let mut right = x + w as i32;
        let place = |(i, (_, deed, _)): (usize, &(Hit, Deed, bool))| {
            if full {
                let y = first + (count - 1 - i) as i32 * (high + 8);
                return Rect::new(x, y, w, high as u32);
            }
            let wide = deed.width();
            let left = right - wide as i32;
            right = left - 10;
            let left = if i == 0 && count > 1 { x } else { left };
            Rect::new(left, first, wide, high as u32)
        };
        let mut places: Vec<_> = answers.iter().enumerate().rev().map(place).collect();
        places.reverse();
        for (at, (hit, deed, working)) in places.into_iter().zip(answers) {
            self.foot_answer(&mut p, at, hit, deed, working);
        }
        let picture = if full {
            Rect::default()
        } else {
            self.making_aside(&mut p, at)
        };
        let (title, detail) = self.making_words();
        let mut card = fit.finish(at, p, title, &detail);
        card.picture = picture;
        (card.radius, card.ground) = (18, PANEL);
        (card.view, card.wheel, card.max) = (view, view, max);
        card
    }
    /// The step's title and the sentence under it.
    fn making_words(&self) -> (&'static str, String) {
        let m = &self.sheet.making;
        if let Some((name, _)) = &m.made {
            let ready = tr_fmt!(
                "Serwer {name} jest gotowy.",
                "The server {name} is ready.",
                "Der Server {name} ist bereit."
            );
            return (web!("auth.setup.inviteTitle"), ready);
        }
        let (title, lead) = match m.step {
            1 => (
                web!("shell.createServerNameTitle"),
                web!("auth.setup.serverDescription"),
            ),
            2 => (
                web!("shell.createServerChannelsTitle"),
                web!("shell.starterChannelsNote"),
            ),
            _ => (
                web!("shell.createServerAccessTitle"),
                web!("shell.createServerAccessLead"),
            ),
        };
        (title, lead.into())
    }
    /// The step line and the cross.
    fn making_head(&self, p: &mut Pen<Hit>, full: bool) {
        let (lit, label, name) = self.making_steps();
        let (x, y, w) = (p.x, p.top(), p.w);
        let high = if full { 44 } else { 28 };
        p.pieces.push(Piece::Steps(x, y + (high - 16) / 2, lit));
        let busy = self.creating();
        let cross = if full {
            Rect::new(x + w as i32 + 8 - 44, y, 44, 44)
        } else {
            Rect::new(x + w as i32 + 14 - 36, y - 8, 36, 36)
        };
        let strong = Face::new(13, 500);
        let row = Rect::new(x, y, w, high as u32);
        let left = x + 31;
        let after = left + strong.width(&label) as i32;
        p.label(left, row, cross.x, &label, strong, BODY);
        p.label(after, row, cross.x, &format!(" · {name}"), SMALL, DIM);
        p.stop(cross, Hit::Close, busy, Said::button(web!("common.close")));
        p.pieces.push(Piece::Cross(cross, Hit::Close, busy));
        p.skip(high as u32);
    }
    /// The answers from the way back to the main one, and which of them is
    /// at work.
    fn making_answers(&self) -> Vec<(Hit, Deed, bool)> {
        let m = &self.sheet.making;
        let deed = |look, label: &str| Deed::new(Place::Steps, look, label);
        if m.made.is_some() {
            let done = deed(Look::Primary, web!("common.done"));
            return vec![(Hit::Save, done, false)];
        }
        let foot = self.making_footer();
        let busy = self.creating();
        let back = if m.step == 1 {
            deed(Look::Quiet, web!("common.cancel"))
        } else {
            deed(Look::Quiet, web!("shell.createServerBack")).icon("arrowLeft", 16)
        };
        let mut all = vec![(Hit::Reset, back.off(busy), false)];
        let off = !foot.ready;
        if let Some(now) = foot.now {
            let working = busy && m.by == Some(By::Now);
            all.push((Hit::Now, deed(Look::Plain, now).off(off), working));
        }
        let working = busy && m.by == Some(By::Create);
        let next = deed(Look::Primary, foot.next).off(off);
        all.push((Hit::Save, next, working));
        all
    }
    /// One answer; one at work keeps its colour, a little faded.
    fn foot_answer(&self, p: &mut Pen<Hit>, at: Rect, hit: Hit, deed: Deed, working: bool) {
        if !working {
            return p.button(at, hit, deed);
        }
        p.stop(at, hit.clone(), true, Said::button(deed.label.clone()));
        let deed = Piece::Button(at, hit, deed.off(false));
        p.pieces.push(Piece::Group(at, Stir::Faded(75), vec![deed]));
    }
    fn making_title(&self, p: &mut Pen<Hit>, full: bool) {
        let (title, lead) = self.making_words();
        let size = if full { 20 } else { 24 };
        if full {
            p.skip(12);
        }
        p.para(title, title_in(size), size * 120, INK);
        let w = p.w;
        p.w = w.min(440);
        p.para(&lead, Face::regular(14), 2100, BODY);
        p.w = w;
    }

    fn making_name(&self, p: &mut Pen<Hit>, full: bool) {
        let m = &self.sheet.making;
        let busy = self.creating();
        self.making_title(p, full);
        p.skip(14);
        let import = Deed::new(Place::Steps, Look::Plain, web!("discordImport.title")).off(busy);
        let high = self.screen().button(36);
        let at = Rect::new(p.x, p.top(), import.width().min(p.w), high);
        p.button(at, Hit::Act(Act::ImportDiscord), import);
        p.skip(high + 6 + 16);
        let label = web!("shell.serverName");
        p.para(label, LABEL, 2080, INK);
        p.skip(7);
        let hint = web!("shell.serverNamePlaceholder");
        let left = p.x;
        let note = m.refused.unwrap_or(web!("shell.serverNameDetail"));
        let under = (note, m.refused.is_some());
        self.step_field(p, (left, p.w), NAME, label, hint, under, full);
        p.skip(2 + 16);
        let label = web!("shell.serverDescription");
        let row = Rect::new(p.x, p.top(), p.w, 21);
        p.label(p.x, row, end(row), label, LABEL, INK);
        let after = p.x + LABEL.width(label) as i32 + 6;
        let optional = web!("shell.createServerOptional");
        p.label(after, row, end(row), optional, SMALL, DIM);
        p.y += laid(2080) + 7.;
        self.step_area(p, full);
        p.skip(4);
    }
    fn making_channels(&self, p: &mut Pen<Hit>, full: bool) {
        let m = &self.sheet.making;
        let (text, voice) = self.slugs();
        self.making_title(p, full);
        p.skip(6 + 16);
        let label = web!("shell.starterTextChannel");
        p.para(label, LABEL, 2080, INK);
        p.skip(7);
        let hint = web!("shell.starterTextChannelName");
        let will = Self::will_create(&text, "#");
        self.step_channel(p, Glyph::Hash, TEXT, label, hint, (&will, false), full);
        p.skip(2 + 16);
        self.step_switch(
            p,
            web!("shell.starterVoiceChannel"),
            web!("shell.starterVoiceChannelDetail"),
            m.voice,
            Act::StarterVoice,
        );
        if m.voice {
            p.skip(2 + 16);
            let label = web!("shell.createServerVoiceChannelName");
            let hint = web!("shell.starterVoiceChannelName");
            let will = Self::will_create(&voice, "");
            let under = if self.clash() {
                (web!("shell.starterChannelsClash"), true)
            } else {
                (&*will, false)
            };
            self.step_channel(p, Glyph::Speaker, VOICE, label, hint, under, full);
        }
        p.skip(4);
    }
    fn making_access(&self, p: &mut Pen<Hit>, full: bool) {
        let m = &self.sheet.making;
        let busy = self.creating();
        self.making_title(p, full);
        p.skip(16);
        let access = web!("shell.createServerStepAccess");
        for (public, title, detail) in [
            (
                false,
                web!("shell.createServerInviteOnly"),
                web!("shell.createServerInviteOnlyDetail"),
            ),
            (
                true,
                web!("shell.createServerPublic"),
                web!("shell.createServerPublicDetail"),
            ),
        ] {
            let on = m.public == public;
            let top = p.y;
            let mut words = Pen::new(p.x + 45, 0, p.w.saturating_sub(60));
            words.y = top + 13.;
            words.para(title, BOLD, 2240, INK);
            words.skip(2);
            words.para(detail, SMALL, 1820, DIM);
            let below = words.y + 13.;
            let at = Rect::new(p.x, p.top(), p.w, (below - top).round() as u32);
            let hit = Hit::Act(Act::Access(public));
            let said = Said::new(Role::RadioButton, title).on(on).note(detail);
            p.choice(at, hit.clone(), access, busy, said);
            let mut pieces = vec![Piece::Choice(at, hit, on)];
            pieces.push(Piece::Dot(Rect::new(at.x + 15, at.y + 14, 18, 18), on));
            pieces.append(&mut words.pieces);
            self.unless(p, busy, at, 60, pieces);
            p.y = below + 8.;
        }
        // `.fields` has no part in this step: the margins are their own.
        p.y += 20. - 8.;
        let notify = web!("server.notifications");
        p.para(notify, LABEL, 2080, INK);
        p.skip(7);
        let high: u32 = if full { 44 } else { 34 };
        let track = Rect::new(p.x, p.top(), p.w, high + 8);
        let line = self.appearance.tones.line_subtle;
        p.pieces.push(Piece::Plate(track, 10, FIELD, Some(line)));
        let half = (p.w.saturating_sub(8 + 3)) / 2;
        for (mentions, label) in [
            (true, web!("shell.notifyMentions")),
            (false, web!("shell.notifyAll")),
        ] {
            let on = m.mentions == mentions;
            let x = if mentions {
                track.x + 4
            } else {
                end(track) - 4 - half as i32
            };
            let at = Rect::new(x, track.y + 4, half, high);
            let hit = Hit::Act(Act::Mentions(mentions));
            let said = Said::new(Role::RadioButton, label).on(on);
            p.choice(at, hit.clone(), notify, busy, said);
            let pop = self.appearance.tones.surface_pop;
            let tile = Piece::Tile {
                at,
                hit: Some(hit),
                radius: 7,
                fill: if on {
                    (OVER, OVER)
                } else {
                    (Color::default(), pop)
                },
                ink: if on { (INK, INK) } else { (BODY, BODY) },
                mark: Mark::Letters(label.into(), Face::new(14, 500), 0),
                off: busy,
            };
            self.unless(p, busy, at, 50, vec![tile]);
        }
        p.skip(track.height + 7);
        p.para(web!("shell.defaultNotificationsDetail"), SMALL, 1885, DIM);
        p.skip(16);
        self.step_switch(
            p,
            web!("shell.voiceJoinSound"),
            web!("shell.voiceJoinSoundDetail"),
            m.sound,
            Act::JoinSound,
        );
        p.skip(4);
    }
    fn making_done(&self, p: &mut Pen<Hit>, full: bool) {
        let m = &self.sheet.making;
        let (title, lead) = self.making_words();
        // The sticker's own margin is trimmed above and below.
        let middle = p.x + (p.w as i32 - 96) / 2;
        let at = Rect::new(middle, (p.y + 28. - 5.5).round() as i32, 96, 96);
        p.pieces.push(Piece::Sticker(at, "05-invite-friends"));
        p.y += 28. + 96. - 5.54 - 9.23 + 14.;
        let size = if full { 20 } else { 24 };
        p.middle(title, title_in(size), size * 120, INK, p.w);
        p.middle(&lead, Face::regular(14), 2100, BODY, 440);
        let (shown, local) = match &m.link {
            Link::Failed => {
                p.skip(10);
                p.middle(web!("auth.setup.inviteFailed"), SMALL, 1885, RED, p.w);
                return p.skip(4);
            }
            Link::Making => (web!("auth.setup.inviteMaking").to_owned(), false),
            Link::Ready(url) => match crate::login::local_invite(url) {
                Some(code) => (code, true),
                None => (url.clone(), false),
            },
        };
        p.skip(22);
        let ready = matches!(m.link, Link::Ready(_));
        let (icon, label) = if m.copied {
            ("check", web!("auth.setup.copied"))
        } else {
            ("copy", web!("auth.setup.copy"))
        };
        let copy = Deed::new(Place::Steps, Look::Plain, label)
            .icon(icon, 16)
            .off(!ready);
        let wide = copy.width();
        let (field, button) = if full {
            let field = Rect::new(p.x, p.top(), p.w, 44);
            (field, Rect::new(p.x, field.y + 52, p.w, 44))
        } else {
            // Beside a finger's button the field stays as it is.
            let high = self.screen().button(42);
            let at = p.top() + (high as i32 - 42) / 2;
            let field = Rect::new(p.x, at, p.w.saturating_sub(wide + 8), 42);
            (field, Rect::new(end(field) + 8, p.top(), wide, high))
        };
        let line = self.appearance.tones.line_subtle;
        p.pieces.push(Piece::Plate(field, 10, FIELD, Some(line)));
        let text = Rect::new(
            field.x + 15,
            field.y,
            field.width.saturating_sub(30),
            field.height,
        );
        p.pieces.push(Piece::Code(text, shown.clone(), BODY));
        p.button(button, Hit::Act(Act::Copy(shown)), copy);
        p.y = (foot(button) + 10) as f32;
        if local {
            self.sharing_note(p, web!("auth.setup.localInvite"), SMALL, 1885, true);
        } else {
            p.middle(web!("auth.setup.inviteHint"), SMALL, 1885, DIM, p.w);
        }
        p.skip(4);
    }

    /// Pieces that are drawn `share` opaque while they cannot be used.
    fn unless(&self, p: &mut Pen<Hit>, off: bool, at: Rect, share: u32, pieces: Vec<Piece<Hit>>) {
        if off {
            p.pieces.push(Piece::Group(at, Stir::Faded(share), pieces));
        } else {
            p.pieces.extend(pieces);
        }
    }
    /// `.input`, from `span`'s left and as wide, and what is written under
    /// it: `note`, or why its words are refused.
    #[allow(clippy::too_many_arguments, reason = "a field and its words")]
    fn step_field(
        &self,
        p: &mut Pen<Hit>,
        (x, w): (i32, u32),
        field: usize,
        name: &str,
        hint: &str,
        (note, refused): (&str, bool),
        full: bool,
    ) {
        let (face, tall) = step_text(full);
        let hit = Hit::Field(field);
        let at = Rect::new(x, p.top(), w, tall as u32);
        let text = Rect::new(x + 15, at.y, w.saturating_sub(30), at.height);
        let busy = self.creating();
        let said = Said::new(Role::TextInput, name);
        let said = if refused {
            said.refused(note)
        } else {
            said.note(note)
        };
        p.stop(at, hit.clone(), busy, said);
        let entry = Entry::new(hit.clone(), self.sheet.field(field), hint, face);
        let pieces = vec![
            Piece::Well(at, hit, Well::Step, refused),
            Piece::Entry(text, entry),
        ];
        self.unless(p, busy, at, 60, pieces);
        p.y += tall;
        p.skip(7);
        p.para(note, SMALL, 1885, if refused { RED } else { DIM });
    }
    fn step_area(&self, p: &mut Pen<Hit>, full: bool) {
        let (face, _) = step_text(full);
        let hit = Hit::Field(ABOUT);
        let at = Rect::new(p.x, p.top(), p.w, 76);
        let text = Rect::new(at.x + 15, at.y + 1, at.width.saturating_sub(30), 74);
        let busy = self.creating();
        let label = web!("shell.serverDescription");
        let said = Said::new(Role::MultilineTextInput, label);
        p.stop(at, hit.clone(), busy, said);
        let hint = web!("shell.serverDescriptionPlaceholder");
        let mut entry = Entry::new(hit.clone(), self.sheet.field(ABOUT), hint, face);
        entry.area = Some(Area {
            pitch: face.size() * 150,
            pad: 10,
            down: self.sheet.down,
            corner: false,
        });
        let pieces = vec![
            Piece::Well(at, hit, Well::Step, false),
            Piece::Entry(text, entry),
        ];
        self.unless(p, busy, at, 60, pieces);
        p.skip(76);
    }
    /// `.channelRow`: the field led by the rail's mark for the channel.
    #[allow(clippy::too_many_arguments, reason = "a field and its words")]
    fn step_channel(
        &self,
        p: &mut Pen<Hit>,
        glyph: Glyph,
        field: usize,
        name: &str,
        hint: &str,
        under: (&str, bool),
        full: bool,
    ) {
        let (_, tall) = step_text(full);
        let size = if full { 44 } else { 42 };
        let y = p.y + (tall - size as f32) / 2.;
        let (tile, mark) = (
            Rect::new(p.x, y.round() as i32, size, size),
            match glyph {
                Glyph::Hash => Mark::Letters("#".into(), BIG, rest_of(y)),
                Glyph::Speaker => Mark::Icon("speaker", 18),
            },
        );
        p.pieces.push(Piece::Tile {
            at: tile,
            hit: None,
            radius: 10,
            fill: (OVER, OVER),
            ink: (BODY, BODY),
            mark,
            off: false,
        });
        let taken = size + 10;
        let span = (p.x + taken as i32, p.w.saturating_sub(taken));
        self.step_field(p, span, field, name, hint, under, full);
    }
    /// `.switchRow`.
    fn step_switch(&self, p: &mut Pen<Hit>, title: &str, detail: &str, on: bool, act: Act) {
        let mut words = Pen::new(p.x, 0, p.w.saturating_sub(44 + 14));
        words.y = p.y;
        words.para(title, BOLD, 2240, INK);
        words.skip(2);
        words.para(detail, SMALL, 1820, DIM);
        let y = (p.y + (words.y - p.y - 26.) / 2.).round() as i32;
        let at = Rect::new(p.x + p.w as i32 - 44, y, 44, 26);
        let hit = Hit::Act(act);
        let said = Said::new(Role::Switch, title).on(on).note(detail);
        p.stop(at, hit.clone(), self.creating(), said);
        p.y = words.y;
        p.add(words);
        p.pieces.push(Piece::Switch(at, hit, on));
    }

    /// `.side`: where the server will live, on the deeper surface at the
    /// card's right. Gives back where the picture of it is, over the hint.
    fn making_aside(&self, p: &mut Pen<Hit>, card: Rect) -> Rect {
        let c = &self.appearance.colors;
        let m = &self.sheet.making;
        let line = self.appearance.tones.line_subtle;
        let side = Rect::new(end(card) - 1 - 380, card.y + 1, 380, card.height - 2);
        // Its right corners are the card's.
        let ground = frame::mix(c[1], c[13], 55);
        p.pieces.push(Piece::Plate(side, 17, ground, None));
        let square = Rect::new(side.x, side.y, 20, side.height);
        p.pieces.push(Piece::Plate(square, 0, ground, None));
        let rule = Rect::new(side.x, side.y, 1, side.height);
        p.pieces.push(Piece::Rule(rule, line));
        let mut q = Pen::new(side.x + 25, side.y + 26, 380 - 49);
        q.para(
            web!("shell.createServerPreview"),
            Face::new(12, 600),
            1920,
            DIM,
        );
        q.skip(12);
        let hint = match m.step {
            _ if m.made.is_some() => web!("shell.createServerPreviewInviteNote"),
            1 => web!("shell.createServerPreviewTile"),
            2 => web!("shell.createServerPreviewChannels"),
            _ if m.public => web!("shell.createServerPreviewDiscoverNote"),
            _ => web!("shell.createServerPreviewInviteNote"),
        };
        if m.made.is_none() && m.step < 3 {
            self.mini_rail(&mut q);
        } else {
            self.mini_card(&mut q);
        }
        let picture = (q.top() - side.y).max(0) as u32;
        q.skip(12);
        q.para(hint, SMALL, 1885, DIM);
        p.pieces.push(Piece::Scroll(side, q.pieces));
        Rect::new(side.x, side.y, side.width, picture)
    }
    /// The new server's name and description, as they stand.
    fn making_named(&self) -> (String, String) {
        match &self.sheet.making.made {
            Some((name, about)) => (name.clone(), about.trim().to_owned()),
            None => (
                self.field_text(NAME).trim().to_owned(),
                self.field_text(ABOUT).trim().to_owned(),
            ),
        }
    }
    /// `.mini`: the end of the server rail with the new tile last, and the
    /// new server's channels.
    fn mini_rail(&self, p: &mut Pen<Hit>) {
        let m = &self.sheet.making;
        let line = self.appearance.tones.line_subtle;
        let servers = &self.shell.servers;
        let from = servers.len().saturating_sub(TILES);
        let tiles = (servers.len() - from + 1) as u32;
        let (text, voice) = self.slugs();
        let mut rows = vec![(Glyph::Hash, web!("shell.textChannels"), text)];
        if m.voice {
            rows.push((Glyph::Speaker, web!("shell.voiceChannels"), voice));
        }
        // 4 px over the name's own 45.4, 4 under it and 12 at the foot.
        let channels = 65.4 + 60. * rows.len() as f32;
        let high = (24. + 48. * tiles as f32 - 8.).max(channels);
        let at = Rect::new(p.x, p.top(), p.w, high.round() as u32 + 2);
        p.pieces.push(Piece::Plate(at, 14, PANEL, None));
        // The rail, whose left corners are the box's.
        let deep = if self.appearance.light() {
            OVER
        } else {
            CANVAS
        };
        let rail = Rect::new(at.x + 1, at.y + 1, 62, at.height - 2);
        p.pieces.push(Piece::Plate(rail, 13, deep, None));
        let square = Rect::new(rail.x + 31, rail.y, 31, rail.height);
        p.pieces.push(Piece::Plate(square, 0, deep, None));
        let mut y = rail.y + 12;
        for (i, name) in servers.iter().enumerate().skip(from) {
            let tile = Rect::new(rail.x + 11, y, 40, 40);
            let picture = self.shell.server_icons.get(&i).cloned();
            p.pieces
                .push(Piece::Server(tile, name.clone(), picture, RAIL));
            y += 48;
        }
        let (name, _) = self.making_named();
        let tile = Rect::new(rail.x + 11, y, 40, 40);
        let mark = Rect::new(rail.x - 4, y + 8, 8, 24);
        let half = Piece::Plate(mark, 3, INK, None);
        let seen = Rect::new(rail.x, mark.y, 4, 24);
        p.pieces.push(Piece::Scroll(seen, vec![half]));
        p.pieces.push(Piece::Server(tile, name.clone(), None, NEW));
        if initials(&name).is_empty() {
            let icon = Rect::new(tile.x + 11, tile.y + 11, 18, 18);
            p.pieces.push(Piece::Icon(icon, "server", ON_BRAND));
        }

        let (left, right) = (end(rail), end(at) - 1);
        let mut q = Pen::new(left, 0, (right - left).max(0) as u32);
        q.y = p.y + 5.;
        let (shown, ink) = match name.as_str() {
            "" => (web!("auth.setup.emptyName"), DIM),
            name => (name, INK),
        };
        q.skip(12);
        let row = Rect::new(left, q.top(), q.w, 22);
        q.label(left + 14, row, right - 14, shown, Face::new(14, 650), ink);
        q.y += 32.4;
        let rule = Rect::new(left, q.top(), q.w, 1);
        q.pieces.push(Piece::Rule(rule, line));
        q.skip(1 + 4);
        let caption = Face::new(11, 600).tracking(80);
        for (glyph, title, slug) in rows {
            // 17.6 px in the middle of 20.
            let row = Row::at(q.y + 11.2, 1760);
            let room = (right - 12 - left - 14).max(0) as u32;
            let title = ellipsize_face(&title.to_uppercase(), caption, room);
            q.text(left + 14, row, title, caption, DIM);
            q.skip(30);
            let label = if slug.is_empty() {
                web!("auth.setup.channelPlaceholder").to_owned()
            } else {
                slug
            };
            let row = Rect::new(left + 6, q.top(), q.w.saturating_sub(12), 30);
            q.pieces.push(Piece::Slot(row, glyph, label, m.step == 2));
            q.skip(30);
        }
        p.add(q);
        p.pieces
            .push(Piece::Plate(at, 14, Color::default(), Some(line)));
        p.y += high + 2.;
    }
    /// `.card`: what a link to the server opens, or what the directory lists
    /// once anyone may join.
    fn mini_card(&self, p: &mut Pen<Hit>) {
        let m = &self.sheet.making;
        let line = self.appearance.tones.line_subtle;
        let (name, about) = self.making_named();
        let (top, first) = (p.y, p.top());
        let mut q = Pen::new(p.x + 21, 0, p.w.saturating_sub(42));
        q.y = top + 21.;
        let kicker = if m.public && m.made.is_none() {
            web!("shell.createServerPreviewDiscover")
        } else {
            web!("shell.createServerPreviewInvite")
        };
        q.para(kicker, Face::new(12, 600), 1920, DIM);
        q.skip(12);
        let tile = Rect::new(q.x, q.top(), 48, 48);
        if initials(&name).is_empty() {
            q.pieces.push(Piece::Plate(tile, 15, FIELD, None));
            let icon = Rect::new(tile.x + 14, tile.y + 14, 20, 20);
            q.pieces.push(Piece::Icon(icon, "server", DIM));
        } else {
            q.pieces
                .push(Piece::Server(tile, name.clone(), None, LARGE));
        }
        let shown = match name.as_str() {
            "" => web!("auth.setup.emptyName"),
            name => name,
        };
        // Lines of 20.4 and 20.8 px, 2 apart, in the tile's middle.
        let left = end(tile) + 12;
        let room = (q.x + q.w as i32 - left).max(0) as u32;
        let large = Face::new(17, 650);
        let shown = ellipsize_face(shown, large, room);
        q.text(left, Row::at(q.y + 2.4, 2040), shown, large, INK);
        let one = tr!("1 osoba", "1 person", "1 Person");
        q.text(left, Row::at(q.y + 24.8, 2080), one, SMALL, DIM);
        q.skip(48 + 12);
        let (text, ink) = match about.as_str() {
            "" => (web!("shell.publicServerNoDescription"), DIM),
            about => (about, BODY),
        };
        for line in text.split('\n') {
            q.para(line, SMALL, 1950, ink);
        }
        q.skip(12);
        let join = Rect::new(q.x, q.top(), q.w, 38);
        q.pieces.push(Piece::Tile {
            at: join,
            hit: None,
            radius: 8,
            fill: (BRAND, BRAND),
            ink: (ON_BRAND, ON_BRAND),
            mark: Mark::Letters(web!("shell.joinServer").into(), BOLD, 0),
            off: false,
        });
        q.skip(38 + 21);
        let at = Rect::new(p.x, first, p.w, (q.y - top).round() as u32);
        p.pieces.push(Piece::Plate(at, 14, ROOM, Some(line)));
        p.y = q.y;
        p.add(q);
    }
}

/// What is typed in a step's field and how tall the field is.
fn step_text(full: bool) -> (Face, f32) {
    if full {
        (BIG, 47.6)
    } else {
        (Face::regular(14), 44.4)
    }
}
