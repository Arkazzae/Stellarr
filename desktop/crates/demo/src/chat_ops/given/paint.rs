//! The lines of a reader's commands under the last message, laid out and
//! drawn after `CommandNotice.module.css`. They take their room from the
//! space the history keeps under its last row, so they scroll with it and
//! no row knows of them. The notices under a message that called a bot have
//! the same look.
use super::*;
use crate::accessibility::{Snapshot, Target};
use crate::chat_ops::event::{line_at, moved, px};
use crate::reading::DAY_LINE;
use crate::transcript::{Top, access};
use accesskit::{Live, Node, Role};
use stellarr_client::chat_ops::agenda::clock;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, baseline};

/// `.notice` in hundredths of a pixel: the air over and under it, and its
/// padding with the border.
const AIR: u32 = 800;
const OVER: u32 = 900;
/// Across, in pixels: the padding with the border, and the gap between the
/// icon, the words and the button.
const PAD: i32 = 13;
const GAP: i32 = 12;
const ICON: u32 = 16;
/// `.icon` with the 2 px over it.
const ICON_BOX: u32 = 1800;
/// `.text`, `.reason` and `.dismiss`, then `.private`, on lines of 1.5.
const WORDS: Face = Face::new(13, 400);
const WORDS_LINE: u32 = 1950;
const PRIVATE: Face = Face::new(12, 400);
const PRIVATE_LINE: u32 = 1800;
/// `.dismiss`: its padding down, in hundredths, and across, in pixels.
const DISMISS: (u32, i32) = (200, 8);

/// A paragraph of a line, from its top in hundredths of a pixel.
struct Words {
    face: Face,
    tall: u32,
    ink: Color,
    top: u32,
    lines: Vec<String>,
}
/// One line, laid out from the corner of the strip under the last message.
pub(super) struct Laid {
    card: Rect,
    words: Vec<Words>,
    pub dismiss: Option<Rect>,
    /// Where the next one starts, in hundredths of a pixel.
    pub end: u32,
}
/// The lines of a channel, with the day over them when it needs one.
struct Lines<'a> {
    day: Option<String>,
    lines: Vec<(&'a Line, Laid)>,
    height: u32,
}

/// The web's page draws a run of spaces and line breaks as one space.
pub(super) fn plain(text: &str) -> String {
    text.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
}
/// The bot's own words for a no, said to be its.
pub(super) fn bots_reason(reason: &str) -> String {
    let reason = plain(reason);
    tr_fmt!(
        "Powód podany przez bota: {reason}",
        "The bot's reason: {reason}",
        "Grund des Bots: {reason}"
    )
}

impl Laid {
    /// A box with what became of a command and the bot's reason, and with
    /// "Zamknij" when it `ends`. It lies `top` hundredths under the corner
    /// it is laid out from, `side` pixels in from both ends of its `w`.
    pub fn of(
        (text, reason): (String, Option<String>),
        ends: bool,
        w: u32,
        side: i32,
        top: u32,
    ) -> Self {
        let wide = w.saturating_sub(2 * side as u32);
        let dismiss =
            ends.then(|| WORDS.width(web!("integration.command.dismiss")) + 2 * DISMISS.1 as u32);
        let taken = 2 * PAD as u32 + ICON + GAP as u32 + dismiss.map_or(0, |w| w + GAP as u32);
        let body = wide.saturating_sub(taken).max(1);
        let own = web!("integration.command.private").to_owned();
        let inside = top + AIR + OVER;
        let mut at = inside;
        let mut words = vec![];
        for (face, tall, ink, said) in [
            (WORDS, WORDS_LINE, INK, Some(text)),
            (WORDS, WORDS_LINE, BODY, reason),
            (PRIVATE, PRIVATE_LINE, DIM, Some(own)),
        ] {
            let Some(said) = said else { continue };
            let lines: Vec<_> = face.wrap(&said, body).map(str::to_owned).collect();
            let top = at;
            at += tall * lines.len() as u32;
            words.push(Words {
                face,
                tall,
                ink,
                top,
                lines,
            });
        }
        let button = WORDS_LINE + 2 * DISMISS.0;
        let least = if dismiss.is_some() { button } else { ICON_BOX };
        let bottom = at.max(inside + least) + OVER;
        let y = px(top + AIR);
        Self {
            card: Rect::new(side, y, wide, (px(bottom) - y) as u32),
            words,
            dismiss: dismiss.map(|w| {
                let y = px(inside);
                let x = side + wide as i32 - PAD - w as i32;
                Rect::new(x, y, w, (px(inside + button) - y) as u32)
            }),
            end: bottom + AIR,
        }
    }
    /// Its box, laid out from (`x`, `y`).
    pub fn card(&self, x: i32, y: i32) -> Rect {
        moved(self.card, x, y)
    }
}

impl Line {
    /// What became of the command, and the bot's own reason for a no.
    fn says(&self) -> (String, Option<String>) {
        let bot = plain(&self.order.command.bot.name);
        let command = plain(&self.order.typed());
        let text = match &self.phase {
            Phase::Pending => tr_fmt!(
                "Oczekiwanie na odpowiedź bota {bot}: {command}",
                "Waiting for {bot} to answer {command}",
                "Warten auf die Antwort von {bot}: {command}"
            ),
            Phase::Declined(_) => tr_fmt!(
                "Bot {bot} odrzucił komendę {command}",
                "{bot} declined {command}",
                "{bot} hat {command} abgelehnt"
            ),
            Phase::Timeout => tr_fmt!(
                "Bot {bot} nie odpowiedział na komendę {command} na czas. Wróciła do pola wiadomości, więc możesz wysłać ją ponownie.",
                "{bot} did not answer {command} in time. It is back in the message field, so you can send it again.",
                "{bot} hat {command} nicht rechtzeitig beantwortet. Der Befehl steht wieder im Nachrichtenfeld und kann erneut gesendet werden."
            ),
            Phase::Invalid => tr_fmt!(
                "Ustawienia serwera zmieniły się, gdy komenda {command} była wykonywana. Wróciła do pola wiadomości, więc możesz wysłać ją ponownie.",
                "The server's settings changed while {command} was running. It is back in the message field, so you can send it again.",
                "Die Einstellungen des Servers haben sich geändert, während {command} lief. Der Befehl steht wieder im Nachrichtenfeld und kann erneut gesendet werden."
            ),
        };
        let reason = match &self.phase {
            Phase::Declined(Some(reason)) => Some(bots_reason(reason)),
            _ => None,
        };
        (text, reason)
    }
}

impl ChatScene {
    /// The lines of channel `room`, from the end of its last message. They
    /// are of this moment, so they stand in today's part of the channel,
    /// which starts with them when its last message is older.
    fn lay_given(&self, room: usize) -> Lines<'_> {
        let g = &self.geometry;
        let w = g.viewport.width.saturating_sub(g.bar);
        let side = if g.w <= 640 { 16 } else { 20 };
        let mut end = 0;
        let mut day = None;
        let mut lines = vec![];
        for line in self.given.lines(room) {
            if lines.is_empty() {
                let now = clock::wall(clock::Timestamp::now(), &clock::zone());
                let today = now.date.to_string();
                let last = self.rooms[room].messages.last();
                if last.is_none_or(|row| row.time.get(..10) != Some(today.as_str())) {
                    day = clock::day_heading(&today, language::current());
                    end = 100 * DAY_LINE;
                }
            }
            let ends = line.phase != Phase::Pending;
            let laid = Laid::of(line.says(), ends, w, side, end);
            end = laid.end;
            lines.push((line, laid));
        }
        let height = end.div_ceil(100);
        Lines { day, lines, height }
    }
    /// How much the lines of channel `room` add under its last message.
    pub(crate) fn given_height(&self, room: usize) -> u32 {
        if self.given.lines(room).next().is_none() {
            return 0;
        }
        self.lay_given(room).height
    }
    /// The open channel's lines and the corner they are laid out from, while
    /// that corner is over the bottom of the screen.
    fn given_on_screen(&self) -> Option<(Lines<'_>, i32, i32)> {
        self.given.lines(self.active).next()?;
        let front = self.channel_front();
        let strip = front.strip();
        let y = front.row_y(front.messages.len()) + front.style.block as i32;
        (y < strip.y + strip.height as i32).then(|| (self.lay_given(self.active), strip.x, y))
    }
    /// "Zamknij" of every line that has one.
    pub(crate) fn given_controls(&self) -> Vec<(Control, Rect)> {
        let Some((given, x, y)) = self.given_on_screen() else {
            return vec![];
        };
        let lines = given.lines.iter();
        lines
            .filter_map(|(line, laid)| Some((Control::Given(line.seq), moved(laid.dismiss?, x, y))))
            .collect()
    }
    pub(crate) fn paint_given(&self, s: &mut Surface) {
        let Some((given, x, y)) = self.given_on_screen() else {
            return;
        };
        let front = self.channel_front();
        let (end, pad) = (front.messages.len(), 64 * front.style.block as i32);
        let nudge = front.nudge_in((end, pad), s.scale(), end, 0);
        if let Some(day) = &given.day {
            let (rule, top) = (self.appearance.tones.line_subtle, Top { y, nudge });
            view::day_line(s, day, front.strip(), (top, top), front.pad, rule);
        }
        s.nudged(nudge, |s| self.paint_given_lines(s, &given, x, y))
    }
    fn paint_given_lines(&self, s: &mut Surface, given: &Lines<'_>, x: i32, y: i32) {
        for (line, laid) in &given.lines {
            let c = Some(Control::Given(line.seq));
            let lit = (self.focus.hovered == c, self.keyed(self.focus.focused == c));
            self.paint_notice_box(s, laid, (x, y), lit);
        }
    }
    /// The box of a line, dashed once it has ended. The pointer and the
    /// keyboard are on its button as `lit` says.
    pub(super) fn paint_notice_box(
        &self,
        s: &mut Surface,
        laid: &Laid,
        (x, y): (i32, i32),
        lit: (bool, bool),
    ) {
        let card = laid.card(x, y);
        if laid.dismiss.is_none() {
            s.border(card, 14, 1, LINE);
        } else {
            shell::dashed(s, card, 14, LINE);
        }
        let left = card.x + PAD;
        icon(s, "bot", left, card.y + 11, ICON, DIM);
        for words in &laid.words {
            for (n, text) in words.lines.iter().enumerate() {
                let top = words.top + words.tall * n as u32;
                let line = line_at(words.face, y, top, words.tall);
                words
                    .face
                    .draw(s, left + ICON as i32 + GAP, line, text, words.ink);
            }
        }
        if let Some(r) = laid.dismiss {
            self.paint_dismiss(s, moved(r, x, y), lit);
        }
    }
    fn paint_dismiss(&self, s: &mut Surface, r: Rect, (hovered, focused): (bool, bool)) {
        let label = web!("integration.command.dismiss");
        let x = r.x + DISMISS.1;
        WORDS.draw(
            s,
            x,
            line_at(WORDS, r.y, DISMISS.0, WORDS_LINE),
            label,
            LILAC,
        );
        if focused || hovered {
            // Chrome's underline: a tenth of the 13 px, one under the
            // baseline.
            let y = r.y + 4 + baseline(13);
            let w = WORDS.width(label);
            s.fill(Rect::new(x, y, w, 1), LILAC);
            let rest = shell::fade(self.rail_tone(LILAC), 77);
            s.fill(Rect::new(x, y + 1, w, 1), rest);
        }
        if focused {
            self.rail_ring(s, r, 0, 2, false);
        }
    }
    /// What a reader is told of the lines: one on its way as a busy status,
    /// what became of one as a note.
    pub(crate) fn accessible_given(&self, tree: &mut Snapshot, area: Rect) {
        let Some((given, x, y)) = self.given_on_screen() else {
            return;
        };
        let at = |id: &str, line| Target::MessageLine(format!("command-{id}"), line);
        let day = Rect::new(area.x, y, area.width, DAY_LINE);
        if let (Some(words), Some(r)) = (&given.day, day.intersection(area)) {
            let mut node = Node::new(Role::Label);
            node.set_value(words.as_str());
            tree.plain(at("day", access::Line::Day), r, node);
        }
        for (line, laid) in &given.lines {
            let Some(r) = laid.card(x, y).intersection(area) else {
                continue;
            };
            let (text, reason) = line.says();
            let own = web!("integration.command.private").to_owned();
            let said = [Some(text), reason, Some(own)].into_iter().flatten();
            let said: Vec<_> = said.collect();
            let pending = line.phase == Phase::Pending;
            let mut node = Node::new(if pending { Role::Status } else { Role::Note });
            node.set_label(said.join("\n"));
            if pending {
                node.set_live(Live::Polite);
                node.set_busy();
            }
            tree.plain(at(&line.id, access::Line::Command), r, node);
        }
    }
}
