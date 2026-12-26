//! A bot's name and slug beside its command, which open its card: who gets
//! what is typed, seen before anything is sent. The web's `BotCardButton`,
//! in the hint beside the list and in the box after the command's name. The
//! keys stay in the field.
use super::arguments::Part;
use super::commands::{px, wide};
use super::registry::{Entry, What};
use super::*;
use stellarr_client::chat_ops::admin::Bot;
use stellarr_ui::text::LineBox;

const FACE: Face = Face::new(12, 400);
/// 12 px at 1.6, in hundredths of a pixel.
const LINE: i32 = 1919;
/// Over the line and under it, in hundredths.
const PAD: i32 = 200;

/// `.botCard` where it stands.
pub(super) struct BotName {
    words: String,
    /// In 64ths of a pixel.
    left: i32,
    /// In hundredths of a pixel.
    top: i32,
}
impl BotName {
    pub const HIGH: i32 = LINE + 2 * PAD;
    /// What it says of the bot `entry` belongs to, in `space` pixels.
    pub fn words(entry: &Entry, space: u32) -> Option<String> {
        Some(shell::ellipsize_face(&entry.owner()?, FACE, space))
    }
    /// How wide it is, in 64ths of a pixel.
    pub fn wide(words: &str) -> i32 {
        wide(FACE, words)
    }
    pub fn at(words: String, left: i32, top: i32) -> Self {
        Self { words, left, top }
    }
    pub fn rect(&self) -> Rect {
        let across = |v: i32| (v + 32).div_euclid(64);
        let (x, y) = (across(self.left), px(self.top));
        let end = across(self.left + Self::wide(&self.words));
        let bottom = px(self.top + Self::HIGH);
        Rect::new(x, y, (end - x) as u32, (bottom - y) as u32)
    }
    /// Underlined under the pointer and with the keys on it.
    pub fn paint(&self, s: &mut Surface, lined: bool) {
        let line = LineBox::below(12, LINE as u32, 0, self.top + PAD);
        FACE.draw_run(s, self.left.into(), line, &self.words, LILAC);
        if lined {
            let r = self.rect();
            let under = line.top(12, 1.) + baseline(12) + 1;
            s.fill(Rect::new(r.x, under, r.width, 1), LILAC);
        }
    }
}

/// What a name of a bot's says that opens its card.
pub(crate) fn opens_card(bot: &str) -> String {
    tr_fmt!(
        "Otwórz kartę bota {bot}",
        "Open the card of the bot {bot}",
        "Karte des Bots {bot} öffnen"
    )
}

impl ChatScene {
    /// The bot whose name can be pressed, and where: of the command in the
    /// field, or of the one chosen in the list where its hint has room.
    fn command_bot(&self) -> Option<(&Bot, Rect)> {
        let (entry, at) = if self.choosing() {
            self.hinted_bot()?
        } else {
            self.argument_bot()?
        };
        let What::Bot(command) = &entry.what else {
            return None;
        };
        Some((&command.bot, at))
    }
    /// The name of the bot `author` where its card hangs off it.
    pub(crate) fn bot_name_shown(&self, author: &str) -> Option<Rect> {
        let (bot, at) = self.command_bot()?;
        (bot.author_id == author && at.width > 0).then_some(at)
    }
    /// The pointer is on the bot's name.
    pub(super) fn over_command_bot(&self) -> bool {
        let at = self.list_pointer();
        at.zip(self.command_bot())
            .is_some_and(|((x, y), (_, r))| r.contains(x, y))
    }
    pub(super) fn press_command_bot(&mut self) {
        if let Some((bot, _)) = self.command_bot() {
            let bot = bot.clone();
            self.open_command_bot(&bot);
        }
    }
    /// The name as a reader's button.
    pub(super) fn accessible_command_bot(&self, tree: &mut Snapshot, focused: bool) {
        let Some((bot, at)) = self.command_bot() else {
            return;
        };
        let name = opens_card(&bot.name);
        let target = Target::Argument(Part::Bot);
        tree.control(target, at, Role::Button, &name, focused);
    }
    /// The name in the box, with the keys on it when `held`.
    pub(super) fn paint_command_bot(&self, s: &mut Surface, name: &BotName, held: bool) {
        let held = self.keyed(held);
        name.paint(s, held || self.over_command_bot());
        if held {
            // `:focus-visible`, square as the button is.
            let r = name.rect();
            let out = Rect::new(r.x - 4, r.y - 4, r.width + 8, r.height + 8);
            s.border(out, 0, 2, self.appearance.tones.accent_quiet);
        }
    }
}
