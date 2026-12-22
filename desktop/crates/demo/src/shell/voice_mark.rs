//! `.ch-act`: what runs on a voice channel, as one icon at the end of its
//! row. A press joins it, or goes back to it from inside.
use super::motion::fade;
use super::servers::NAMED;
use super::*;
use stellarr_client::chat_ops::activities::Live;
use stellarr_ui::text::LineBox;

impl ChatScene {
    fn runs_on(&self, i: usize) -> Option<&Live> {
        self.channel_activity(&self.voice.as_ref()?.rooms.get(i)?.id)
    }
    /// The mark in a voice channel's row, always there while something runs:
    /// at the row's edge, or before the cog.
    pub(super) fn voice_mark(&self, row: Control, r: Rect) -> Option<(Control, Rect)> {
        let Voice(i) = row else { return None };
        self.runs_on(i)?;
        let cog = self.row_cog(row, r).map_or(0, |(_, cog)| cog.width);
        let sizes = self.rail_sizes();
        let x = r.x + (r.width - cog - sizes.mark) as i32 - 2;
        let y = r.y + (sizes.row - sizes.mark) as i32 / 2;
        Some((VoiceMark(i), Rect::new(x, y, sizes.mark, sizes.mark)))
    }
    /// No seat is left there for you: the mark tells so and takes no press,
    /// which would seat you in the call and then fail at the activity.
    pub(super) fn voice_mark_full(&self, i: usize) -> bool {
        (self.runs_on(i)).is_some_and(|live| live.full(&self.shell.me_id))
    }
    /// What the mark is called: the activity, who is inside and what a press
    /// does.
    pub(crate) fn voice_mark_words(&self, i: usize) -> Option<String> {
        let live = self.runs_on(i)?;
        let (name, count) = (&live.name, live.participants.len());
        Some(if live.participants.contains(&self.shell.me_id) {
            tr_fmt!(
                "{name}: jesteś w środku. Kliknij, aby wrócić.",
                "{name}: you are inside. Click to go back.",
                "{name}: Du bist dabei. Zum Zurückkehren klicken."
            )
        } else if self.voice_mark_full(i) {
            tr_fmt!(
                "{name}: komplet, {count} os. w środku.",
                "{name}: full, {count} inside.",
                "{name}: voll, {count} dabei."
            )
        } else {
            tr_fmt!(
                "{name}: {count} os. w środku. Kliknij, aby dołączyć.",
                "{name}: {count} inside. Click to join.",
                "{name}: {count} dabei. Zum Beitreten klicken."
            )
        })
    }
    pub(super) fn press_voice_mark(&mut self, i: usize) {
        if self.voice_mark_full(i) {
            return;
        }
        let room = self.voice.as_ref().and_then(|v| v.rooms.get(i));
        if let Some(channel) = room.map(|room| room.id.clone()) {
            self.join_channel_activity(&channel);
        }
    }
    pub(super) fn paint_voice_mark(&self, s: &mut Surface, i: usize, r: Rect) {
        let Some(live) = self.runs_on(i) else { return };
        if !self.voice_mark_full(i) {
            // The pointer rings it: 2 px of the accent round the box.
            let lit = self.rail_hover(VoiceMark(i));
            self.rail_wash(s, r, 7, self.appearance.tones.surface_pop, lit);
            if lit > 0 {
                let ring = Rect::new(r.x - 2, r.y - 2, r.width + 4, r.height + 4);
                s.border(ring, 9, 2, fade(self.rail_tone(BRAND), lit));
            }
        }
        let inset = (r.width as i32 - 18) / 2;
        self.activity_mark(s, &live.install, &live.name, r.x + inset, r.y + inset, 18);
    }
    /// The mark's name once the pointer has rested on it, as the browser
    /// shows a title: under the mark, on the tiles' card.
    pub(super) fn paint_voice_mark_tip(&self, s: &mut Surface, i: usize) {
        let mut mark = None;
        self.nav(|row, r| {
            if row == Voice(i) {
                mark = self.voice_mark(row, r)
            }
        });
        let Some(((_, r), words)) = mark.zip(self.voice_mark_words(i)) else {
            return;
        };
        if self.focus.pressed.is_some() || s.play("voice.tip", i, &NAMED) < 1. {
            return;
        }
        let window = self.geometry.w as i32;
        let w = (width(&words, 13) + 20).min(window as u32 - 12);
        let x = r.x.min(window - 6 - w as i32);
        let card = Rect::new(x, r.y + r.height as i32 + 6, w, 30);
        self.rail_pop_shadow(s, card, 8, 255);
        s.rounded(card, 8, CANVAS);
        s.border(card, 8, 1, LINE);
        let y = LineBox::centred(13, card.y, card.height);
        view::label(s, x + 10, y, x + w as i32 - 8, &words, 13, INK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene() -> ChatScene {
        let mut c = ChatScene::connected(1280, 800, "Test".into(), "Ja".into(), vec!["a".into()]);
        c.voice = Some(stellarr_client::voice::fixture());
        c.me_id("ja".into());
        c
    }
    fn live(participants: &[&str], seats: Option<usize>) -> Live {
        Live {
            install: "quiz".into(),
            participants: participants.iter().map(|p| p.to_string()).collect(),
            host: participants[0].into(),
            name: "Orbita".into(),
            seats,
            icon: None,
        }
    }
    fn at(c: &ChatScene, wanted: Control) -> Option<Rect> {
        let list = c.controls();
        list.into_iter().find(|(b, _)| *b == wanted).map(|(_, r)| r)
    }

    #[test]
    fn a_voice_channel_shows_what_runs_there_to_everyone() {
        let mut c = scene();
        let row = at(&c, Voice(0)).unwrap();
        assert!(at(&c, VoiceMark(0)).is_none());
        c.activities_running([("Przy ognisku".to_owned(), live(&["ola"], None))].into());
        let mark = at(&c, VoiceMark(0)).unwrap();
        assert_eq!(
            (mark.x, mark.y, mark.width),
            (row.x + row.width as i32 - 26, row.y + 4, 24)
        );
        assert!(at(&c, VoiceMark(1)).is_none());
        // The name gives it room, and the cog takes the edge.
        assert_eq!(c.row_main(Voice(0), row).width, row.width - 26);
        c.composer_permissions(vec!["manageChannels".into()]);
        c.event(Event::Move(mark.x + 12, mark.y + 12), 0);
        assert_eq!(c.focus.hovered, Some(VoiceMark(0)));
        assert_eq!(at(&c, VoiceMark(0)).unwrap().x, mark.x - 20);

        c.activity_running("Przy ognisku".into(), None);
        assert!(at(&c, VoiceMark(0)).is_none());
    }

    #[test]
    fn the_mark_says_who_is_inside_and_turns_nobody_away_later() {
        let mut c = scene();
        let words = |c: &ChatScene| c.voice_mark_words(0).unwrap();
        let mut told = |live| {
            c.activity_running("Przy ognisku".into(), Some(live));
            (words(&c), c.voice_mark_full(0))
        };
        assert_eq!(
            told(live(&["ola", "ela"], Some(3))),
            (
                "Orbita: 2 os. w środku. Kliknij, aby dołączyć.".into(),
                false
            )
        );
        assert_eq!(
            told(live(&["ola", "ela"], Some(2))),
            ("Orbita: komplet, 2 os. w środku.".into(), true)
        );
        assert_eq!(
            told(live(&["ola", "ja"], Some(2))),
            (
                "Orbita: jesteś w środku. Kliknij, aby wrócić.".into(),
                false
            )
        );
    }

    #[test]
    fn a_full_activity_takes_no_press() {
        let mut c = scene();
        let full = live(&["ola"], Some(1));
        c.activity_running("Przy ognisku".into(), Some(full));
        let r = at(&c, VoiceMark(0)).unwrap();
        for e in [Event::Move(r.x + 4, r.y + 4), Event::Down, Event::Up] {
            c.event(e, 0);
        }
        assert_eq!(c.voice.as_ref().unwrap().current, None);
        // Nor does the keyboard stop on it.
        let mut stops = vec![];
        let mut next = c.next(None, false);
        while let Some(stop) = next.filter(|stop| !stops.contains(stop)) {
            stops.push(stop);
            next = c.next(Some(stop), false);
        }
        assert!(stops.contains(&Voice(0)) && !stops.contains(&VoiceMark(0)));
    }
}
