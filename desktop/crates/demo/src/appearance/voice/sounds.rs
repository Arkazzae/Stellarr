//! "Dźwięki": what the room hears when one walks in, and what one hears of
//! the others.
use super::checks::STATUS;
use super::rows::{COUNT, Column};
use super::*;
use crate::controls::Place;
use stellarr_client::voice::board::Library;
use stellarr_client::voice::memo::Playback;

/// The sounds of one's servers, and the one chosen to be heard by.
#[derive(Default)]
pub(super) struct Sounds {
    pub library: Option<Library>,
    /// It is to be fetched, and with `reloading` the pane says it is.
    pub load: bool,
    reloading: bool,
    failed: bool,
    /// The choice still to be sent and the one on its way, empty for no
    /// sound. What was just chosen is shown until the server answers.
    pub wanted: Option<String>,
    pub sending: Option<String>,
    /// The sound to be played to its chooser, and the one playing.
    pub audition: Option<String>,
    pub playback: Option<Playback>,
}
impl Sounds {
    /// The chosen sound, or none.
    pub fn chosen(&self) -> Option<&str> {
        let saved = self.library.as_ref().and_then(|l| l.selected_id.as_deref());
        let asked = self.wanted.as_deref().or(self.sending.as_deref());
        asked.or(saved).filter(|id| !id.is_empty())
    }
    fn offered(&self, id: &str) -> bool {
        let servers = self.library.iter().flat_map(|l| &l.servers);
        servers.flat_map(|s| &s.sounds).any(|s| s.id == id)
    }
    /// The chosen sound is of a server that was left.
    fn missing(&self) -> bool {
        self.library.is_some() && self.chosen().is_some_and(|id| !self.offered(id))
    }
    pub fn can_audition(&self) -> bool {
        self.chosen().is_some_and(|id| self.offered(id))
    }
    pub fn reload(&mut self) {
        (self.load, self.reloading, self.failed) = (true, true, false);
    }
    pub fn refused(&mut self) {
        (self.reloading, self.failed) = (false, true);
    }
    pub fn arrived(&mut self, library: Library, chosen: bool) {
        if chosen {
            self.sending = None;
        }
        (self.reloading, self.failed) = (false, false);
        self.library = Some(library);
    }
    pub fn left(&mut self) {
        (self.playback, self.audition) = (None, None);
    }
    /// The line under the field: why the list may be missing or empty.
    pub fn status(&self) -> &'static str {
        if self.reloading || self.library.is_none() && !self.failed {
            web!("voice.joinSoundLoading")
        } else if self.missing() {
            web!("voice.joinSoundUnavailableHint")
        } else if !self.failed && self.library.as_ref().is_some_and(|l| l.servers.is_empty()) {
            web!("voice.joinSoundEmpty")
        } else {
            ""
        }
    }
    pub(super) fn offer(&self) -> Offer {
        // Nothing is claimed about a choice that is not known yet.
        let Some(library) = &self.library else {
            return Offer::default();
        };
        let row = |label: String, id: &str| Row {
            label,
            group: None,
            id: id.into(),
        };
        let chosen = self.chosen().unwrap_or_default();
        let mut rows = vec![row(web!("voice.joinSoundNone").into(), "")];
        // It is still the stored one, and stays until another is chosen.
        if self.missing() {
            rows.push(row(web!("voice.joinSoundUnavailable").into(), chosen));
        }
        for server in &library.servers {
            for (i, sound) in server.sounds.iter().enumerate() {
                rows.push(Row {
                    group: (i == 0).then(|| server.server_name.clone()),
                    ..row(format!("{} {}", sound.glyph, sound.name), &sound.id)
                });
            }
        }
        Offer {
            chosen: rows.iter().position(|row| row.id == chosen),
            hint: String::new(),
            rows,
        }
    }
}

pub(super) fn audition_button() -> Button<'static> {
    Button::new(Look::Plain, web!("voice.joinSoundPreview"))
        .small()
        .icon("play", 15)
}

impl ChatScene {
    pub(super) fn choose_sound(&mut self, id: String) {
        self.appearance.voice.sounds.wanted = Some(id);
    }
    pub(in crate::appearance) fn sounds_pane(&self, p: &mut Pane) {
        if self.account_missing(p) {
            return;
        }
        let sounds = &self.appearance.voice.sounds;
        let mut c = Column::new(p.x, p.width, p.fine() * 100 / 64, self.screen());
        // First, because it is the one sound here that others hear.
        c.heading(web!("voice.joinSound"));
        c.open();
        let most = sounds.library.as_ref().map_or(5., |l| l.max_seconds);
        let detail = tr_fmt!(
            "Usłyszą go wszyscy w kanale, gdy do niego dołączysz. Leci najwyżej {} s.",
            "Everyone in the channel hears it when you walk in. It plays for at most {} s.",
            "Jeder im Kanal hört es, wenn man reinkommt. Es spielt für höchstens {} s.",
            most.round() as u32
        );
        let title = web!("voice.joinSoundChoice");
        c.paired(title, &detail, |c| {
            let button = audition_button();
            let wide = Place::Sheet.width(&button);
            let room = c.room;
            // `flex: 1 1 220px`, and the button under it where both no
            // longer fit in the row.
            let beside = room >= 220 + 12 + wide;
            // `max-width`, which a phone's field has none of.
            let most = if c.phone() { room } else { 320 };
            c.room = if beside { room - 12 - wide } else { room }.min(most);
            let (left, top) = (c.left, c.y);
            c.select(Knob::JoinSound, title);
            if beside {
                let foot = c.y;
                c.left += c.room as i32 + 12;
                c.y = top + (foot - top - 100 * c.high(&button) as i32) / 2;
                c.room = wide;
                c.button(Knob::Audition, &button);
                c.y = foot;
            } else {
                c.room = room;
                c.y += 1200;
                c.button(Knob::Audition, &button);
            }
            (c.left, c.room) = (left, room);
            // The line keeps its margin while it says nothing.
            c.y += 400;
            c.text(sounds.status(), STATUS, COUNT, DIM);
            if sounds.failed {
                c.notice(
                    [
                        web!("voice.joinSoundFailed"),
                        web!("voice.joinSoundFailedDetail"),
                        "sound",
                    ],
                    Knob::Reload,
                );
            }
        });
        c.close();
        c.heading(web!("sounds.inCall"));
        c.open();
        let target = Target::Switch("joinLeaveSound");
        c.switch(
            target,
            web!("preference.joinLeaveSound"),
            web!("preference.joinLeaveSoundDetail"),
            self.failed(target),
        );
        if let Some(v) = &self.voice {
            let (title, knob) = (web!("voice.soundboardVolume"), Knob::Dial(Dial::Soundboard));
            c.paired(title, web!("sounds.soundboardVolumeDetail"), |c| {
                c.slider(knob, title, &reading(v, knob), 44)
            });
        }
        c.close();
        p.set_fine(c.y * 16 / 25);
        p.items.append(&mut c.items);
        p.decor.append(&mut c.decor);
    }
}
