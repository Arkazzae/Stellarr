//! "Motyw z BetterDiscord", the dialog of the web's `BetterDiscordDialog.tsx`:
//! a theme from a file, an address or a search, what comes across from it in
//! the miniature and in words, and what does not. Nothing changes until
//! "Zastosuj", and a wallpaper is fetched only where it is asked for.
use super::question::Asked;
use super::wallpaper::{Source, Task};
use super::write;
use super::*;
use stellarr_client::chat_ops::appearance::Backdrop;
use stellarr_client::chat_ops::appearance::better_discord::{
    Answer, Ask, Asked as Waiting, Conversion, Found, Group, Refusal, Wallpaper,
};
mod card;
#[cfg(test)]
mod tests;

/// Where a search without words leads.
const THEMES: &str = "https://betterdiscord.app/themes";
/// `maxLength` of the address.
const MOST: usize = 4096;

/// What the keyboard or the pointer is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spot {
    Pick,
    Address,
    Read,
    /// A theme that was found, by its group and place.
    Choice(usize, usize),
    /// Whether the wallpaper is wanted too.
    Picture,
    No,
    Yes,
}
enum Step {
    Idle,
    Reading,
    Failed(&'static str),
    Results(Vec<Group>),
    Ready(Box<Conversion>),
}
pub(in crate::appearance) struct Dialog {
    address: Draft,
    step: Step,
    picture: bool,
    /// The theme is being applied, and its wallpaper is on the way.
    coming: bool,
    problem: Option<&'static str>,
    waiting: Option<Waiting>,
    on: Spot,
    /// Where a press began: None beside the card and its controls.
    down: Option<Option<Spot>>,
    scroll: i32,
    /// How far each list of found themes is scrolled.
    lists: [i32; 3],
}
impl Dialog {
    /// The address has the keyboard.
    pub fn writes(&self) -> bool {
        self.on == Spot::Address
    }
    pub fn new() -> Self {
        Self {
            address: Draft::default(),
            step: Step::Idle,
            picture: false,
            coming: false,
            problem: None,
            waiting: None,
            on: Spot::Pick,
            down: None,
            scroll: 0,
            lists: [0; 3],
        }
    }
    fn conversion(&self) -> Option<&Conversion> {
        match &self.step {
            Step::Ready(theme) => Some(theme),
            _ => None,
        }
    }
    fn off(&self, spot: Spot) -> bool {
        let applying = self.coming;
        match spot {
            Spot::Pick | Spot::Read => applying || matches!(self.step, Step::Reading),
            Spot::No | Spot::Yes => applying,
            _ => false,
        }
    }
    /// The theme's wallpaper, when it is to come too.
    fn wanted(&self) -> Option<&Wallpaper> {
        let theme = self.conversion().filter(|_| self.picture)?;
        theme.wallpaper.as_ref()
    }
    /// Whether there is anything to apply.
    fn applies(&self) -> bool {
        let colours = |theme: &Conversion| theme.palette.is_some() || theme.accent.is_some();
        self.conversion().is_some_and(colours) || self.wanted().is_some()
    }
    fn begin(&mut self) {
        self.step = Step::Reading;
        self.problem = None;
        self.picture = false;
        self.waiting = None;
        self.lists = [0; 3];
        // What was found goes, and the keyboard cannot stay on it.
        if matches!(self.on, Spot::Choice(..) | Spot::Picture | Spot::Yes) {
            self.on = Spot::Address
        }
    }
    /// The wallpaper did not get onto the account, so nothing is applied.
    pub fn refuse(&mut self, why: &'static str) {
        self.coming = false;
        self.problem = Some(why);
    }
}
fn refused(why: Refusal) -> &'static str {
    match why {
        Refusal::NotHttps => web!("theme.bd.notHttps"),
        Refusal::NotFound => web!("theme.bd.notFound"),
        Refusal::Invalid => web!("theme.bd.invalidAddress"),
        Refusal::TooLarge => web!("theme.bd.tooLarge"),
        Refusal::Failed => web!("theme.bd.failed"),
    }
}

impl ChatScene {
    /// Starts reading a theme or its wallpaper; `wake` is called once the
    /// answer waits for [`Self::receive_theme_file`].
    pub fn read_theme(&mut self, ask: Ask, wake: impl FnOnce() + Send + 'static) {
        if let Some(dialog) = &mut self.appearance.looks.bring {
            if !matches!(ask, Ask::Picture(_)) {
                dialog.begin()
            }
            dialog.waiting = Some(ask.send(wake));
        }
    }
    /// What was read, if anything came.
    pub(super) fn receive_brought(&mut self) -> bool {
        // A dialog that was closed meanwhile has it once it opens again.
        let looks = &mut self.appearance.looks;
        let Some(dialog) = looks.bring.as_mut().or(looks.brought.as_mut()) else {
            return false;
        };
        let Some(answer) = dialog.waiting.as_mut().and_then(Waiting::take) else {
            return false;
        };
        dialog.waiting = None;
        match answer {
            Ok(Answer::Found(Found::Theme(theme, _))) => dialog.step = Step::Ready(theme),
            Ok(Answer::Found(Found::Choices(groups))) => dialog.step = Step::Results(groups),
            Ok(Answer::Picture(data)) => self.change_wallpaper(Task::Bring(Source::Bytes(data))),
            Err(_) if dialog.coming => dialog.refuse(web!("theme.bd.pictureUnreachable")),
            Err(why) => dialog.step = Step::Failed(refused(why)),
        }
        true
    }
    /// "Zastosuj": the theme becomes the person's own, once its wallpaper is
    /// on the account where one is wanted.
    pub(in crate::appearance) fn take_brought(&mut self) {
        let Some(dialog) = &mut self.appearance.looks.bring else {
            return;
        };
        match dialog.wanted() {
            Some(picture) => {
                let ask = Ask::Picture(picture.url.clone());
                dialog.coming = true;
                dialog.problem = None;
                self.action = Some(Action::ReadTheme(ask));
            }
            None => self.finish_brought(None),
        }
    }
    /// The theme is taken; `placeholder` stands in for the wallpaper it came
    /// with until that is loaded.
    pub(in crate::appearance) fn finish_brought(&mut self, placeholder: Option<Arc<str>>) {
        let mut theme = self.appearance.current.clone();
        let looks = &mut self.appearance.looks;
        let Some(mut dialog) = looks.bring.take() else {
            return;
        };
        dialog.coming = false;
        dialog.problem = None;
        if let Some(brought) = dialog.conversion() {
            let palette = brought.palette.as_ref();
            // A palette brings its own accent when the theme set none.
            if let Some(accent) = brought.accent.or(palette.map(|p| p.accent)) {
                theme.accent = Some(accent)
            }
            if let Some(palette) = palette {
                theme.custom = Some(palette.clone().into());
                theme.own = true;
                theme.preset = 0;
                theme.light = false;
                theme.system = false;
            }
        }
        if let Some(picture) = dialog.wanted() {
            let usual = Backdrop::default();
            theme.wallpaper = Some(Backdrop {
                shade: picture.shade.unwrap_or(usual.shade),
                placeholder,
                ..usual
            });
        }
        looks.brought = Some(dialog);
        self.choose_theme(theme)
    }
    fn bring_action(&mut self, spot: Spot) {
        let custom = self.appearance.current.custom.clone();
        let Some(dialog) = &mut self.appearance.looks.bring else {
            return;
        };
        if dialog.off(spot) {
            return;
        }
        let address = match spot {
            Spot::Address => return,
            Spot::Pick => {
                self.action = Some(Action::PickTheme);
                return;
            }
            Spot::Picture => {
                dialog.picture = !dialog.picture;
                return;
            }
            Spot::No => {
                let looks = &mut self.appearance.looks;
                looks.brought = looks.bring.take();
                return;
            }
            Spot::Yes => {
                let palette = dialog.conversion().and_then(|c| c.palette.as_ref());
                return match custom.filter(|_| palette.is_some()) {
                    Some(mine) => {
                        let name = own_name(&mine).to_owned();
                        self.ask_theme_question(Asked::Bring, Some(name))
                    }
                    None => self.take_brought(),
                };
            }
            Spot::Read => match dialog.address.body.trim() {
                "" => THEMES.to_owned(),
                typed => typed.to_owned(),
            },
            Spot::Choice(group, i) => {
                let Step::Results(groups) = &dialog.step else {
                    return;
                };
                let found = groups.get(group).and_then(|group| group.choices.get(i));
                let Some(found) = found else { return };
                found.url.clone()
            }
        };
        self.action = Some(Action::ReadTheme(Ask::Address(address)));
    }
    /// While the dialog is open it takes every input of the sheet.
    pub(super) fn bring_event(&mut self, e: &Event) -> bool {
        let dialog = self.appearance.looks.bring.as_ref();
        let Some(laid) = dialog.map(|dialog| self.bring_laid(dialog)) else {
            return false;
        };
        if let Event::Move(x, y) = e {
            self.pointer = Some((*x, *y));
        }
        let pointer = self.pointer;
        let Some(dialog) = &mut self.appearance.looks.bring else {
            return false;
        };
        let over = pointer.and_then(|at| laid.under(at));
        let outside = pointer.is_some_and(|(x, y)| !laid.frame.contains(x, y));
        let mut answer = None;
        match e {
            Event::Move(x, _) if dialog.down == Some(Some(Spot::Address)) => {
                let to = dialog.under(&laid, *x).map(|u| self.clicks.drag(&u));
                if let Some(to) = to {
                    dialog.address.pick(to)
                }
            }
            Event::Leave | Event::Blur => {
                self.pointer = None;
                dialog.down = None;
            }
            Event::Down => {
                dialog.down = Some(over);
                if let Some(spot) = over {
                    dialog.on = spot;
                }
                if let (Some(Spot::Address), Some((x, _))) = (over, pointer) {
                    let to = dialog.under(&laid, x).map(|u| self.clicks.press(&u));
                    if let Some(to) = to {
                        dialog.address.pick(to)
                    }
                }
            }
            // A press has to end where it began, beside the card too.
            Event::Up => match dialog.down.take() {
                Some(Some(spot)) if over == Some(spot) => answer = Some(spot),
                Some(None) if outside => answer = Some(Spot::No),
                _ => {}
            },
            Event::Scroll(by) => dialog.roll(&laid, pointer, *by),
            Event::Tab { reverse } => {
                let stops: Vec<_> = (laid.spots.iter())
                    .map(|(spot, _)| *spot)
                    .filter(|spot| !dialog.off(*spot))
                    .collect();
                let n = stops.len();
                let next = match stops.iter().position(|spot| *spot == dialog.on) {
                    Some(i) if *reverse => (i + n - 1) % n,
                    Some(i) => (i + 1) % n,
                    None => 0,
                };
                if let Some(spot) = stops.get(next) {
                    dialog.on = *spot;
                    dialog.show(&laid);
                }
            }
            Event::Key(Key::Escape) => answer = Some(Spot::No),
            Event::Key(Key::Enter) if dialog.on == Spot::Address => answer = Some(Spot::Read),
            _ if dialog.on == Spot::Address => {
                let fits = |text: &str| {
                    text.chars().count() <= MOST && !text.chars().any(char::is_control)
                };
                let copied = match e {
                    // What is copied from a page often ends with a new line.
                    Event::Text(text) => {
                        let line = text.trim_end_matches(['\r', '\n']);
                        write(&mut dialog.address, &Event::Text(line.into()), fits)
                    }
                    e => write(&mut dialog.address, e, fits),
                };
                if let Some(text) = copied.flatten() {
                    self.action = Some(Action::Copy(text))
                }
            }
            Event::Key(Key::Enter) => answer = Some(dialog.on),
            Event::Text(text) if text == " " => answer = Some(dialog.on),
            _ => {}
        }
        if let Some(spot) = answer {
            self.bring_action(spot)
        }
        true
    }
}
