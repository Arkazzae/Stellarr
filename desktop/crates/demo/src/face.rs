//! One person's face, as the web's `Avatar` draws it everywhere: the picture
//! or the mascot on their colour, the presence dot cut out of the ground it
//! lies on, and the ring while they speak.
use super::*;
use stellarr_ui::motion::{Keyframes, Pose, STANDARD, Timing};

/// `.av`: `box-shadow 160ms var(--ease-standard)`.
const RING: Timing = Timing::new(160, STANDARD);

/// `speakPop`: a face on a tile as its owner starts to speak.
const POP: Keyframes<Pose> = Keyframes::new(
    600,
    STANDARD,
    Pose::REST,
    &[
        (0., Pose::REST),
        (0.3, Pose::REST.scaled(1.06)),
        (1., Pose::REST),
    ],
);

/// How the face of `user` on a call's tile stands: a tile is ringed itself
/// while they speak, so the face only swells once as they start.
pub(crate) fn speaking_pop(s: &mut Surface, user: &str, speaking: bool) -> Pose {
    if speaking {
        s.play("call face", user, &POP)
    } else {
        Pose::REST
    }
}

/// Whether a presence says that somebody is not here.
pub(crate) fn away(presence: &str) -> bool {
    matches!(presence, "offline" | "invisible" | "")
}

impl ChatScene {
    /// A face at `at`, with its presence. None is someone in a call: there
    /// speech is shown instead, and the face keeps its colour. `ground` is
    /// the web's `--pdot-line`, the colour under the dot: PANEL unless the
    /// rules of the place set another, as the rows of friends do.
    pub(crate) fn person_face(
        &self,
        s: &mut Surface,
        at: Rect,
        id: &str,
        presence: Option<&str>,
        ground: Color,
    ) {
        self.bare_face(s, at, id, !presence.is_some_and(away));
        if let Some(presence) = presence {
            let tones = &self.appearance.tones;
            view::presence_dot(s, at.x, at.y, at.width, presence, ground, tones);
        }
    }
    /// A face with no presence on it, as in the lists of settings, drained of
    /// colour for somebody who is not here.
    pub(crate) fn bare_face(&self, s: &mut Surface, at: Rect, id: &str, here: bool) {
        if here {
            view::avatar(self, s, at.x, at.y, at.width, id, None);
        } else {
            self.drained_face(s, at, id);
        }
    }
    /// The face of somebody away, or of a blocked person, whose presence is
    /// not ours to see: no colour behind it.
    pub(crate) fn drained_face(&self, s: &mut Surface, at: Rect, id: &str) {
        s.rounded(at, at.width / 2, self.appearance.tones.face_away);
        self.paint_face(s, id, at);
    }
    /// The accent ring round the face at `at` while its owner speaks, 2 px
    /// wide and touching it. It fades with them, so call it in every frame
    /// that draws the face, before the face. One person may show in several
    /// places at once: `place` names this one.
    pub(crate) fn speaking_ring(&self, s: &mut Surface, place: &str, at: Rect, id: &str, on: bool) {
        let level = s.ease("face.ring", (place, id), if on { 1f32 } else { 0. }, RING);
        if level <= 0. {
            return;
        }
        let ring = Rect::new(at.x - 2, at.y - 2, at.width + 4, at.height + 4);
        // The shadow spreads from the face's edge as it fades in.
        let side = at.width as f32;
        let pose = Pose::faded(level).scaled((side + 4. * level) / (side + 4.));
        s.group(pose, ring, |s| s.rounded(ring, ring.width / 2, BRAND));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_ui::motion::Reduce;

    fn pixel(s: &Surface, x: i32, y: i32) -> [u8; 3] {
        let i = (y as usize * s.width() as usize + x as usize) * 4;
        s.pixels()[i..i + 3].try_into().unwrap()
    }
    fn bytes(c: Color) -> [u8; 3] {
        [c.r, c.g, c.b]
    }

    #[test]
    fn a_face_shows_who_is_away_and_who_is_in_a_call() {
        let scene = ChatScene::connected(400, 300, "Klub".into(), "Ja".into(), vec!["a".into()]);
        let tones = &scene.appearance.tones;
        let ground = Color::rgb(1, 2, 3);
        let own = view::identity("ada").0;
        let drawn = |presence| {
            let mut s = Surface::new(60, 60);
            s.clear(ground);
            scene.person_face(&mut s, Rect::new(10, 10, 32, 32), "ada", presence, ground);
            // The disc shows round the mascot, the dot's middle is at 40, 40.
            let disc = |c| s.pixels().chunks(4).any(|p| p[..3] == bytes(c));
            (disc(own), disc(tones.face_away), pixel(&s, 40, 40))
        };
        assert_eq!(
            drawn(Some("online")),
            (true, false, bytes(tones.presence_online))
        );
        // Hollow, down to the ground it was told of.
        assert_eq!(drawn(Some("offline")), (false, true, bytes(ground)));
        assert_eq!(drawn(None), (true, false, bytes(ground)));
    }

    /// `.us-brand .av` widens the 32 px face and leaves its dot alone.
    #[test]
    fn the_face_of_the_settings_has_the_small_ones_dot() {
        let scene = ChatScene::connected(400, 300, "Klub".into(), "Ja".into(), vec!["a".into()]);
        let green = bytes(scene.appearance.tones.presence_online);
        let across = |size: u32| {
            let mut s = Surface::new(80, 80);
            let at = Rect::new(10, 10, size, size);
            scene.person_face(&mut s, at, "ada", Some("online"), PANEL);
            // Its middle is 2 px in from the face's corner.
            let edge = 10 + size as i32;
            let near = |p: [u8; 3]| p.iter().zip(green).all(|(a, b)| a.abs_diff(b) < 40);
            (edge - 6..80)
                .filter(|x| near(pixel(&s, *x, edge - 2)))
                .count()
        };
        assert_eq!([32, 36, 40].map(across), [6, 6, 8]);
    }

    #[test]
    fn the_ring_fades_with_speech_and_then_rests() {
        let scene = ChatScene::connected(400, 300, "Klub".into(), "Ja".into(), vec!["a".into()]);
        let mut s = Surface::new(60, 60);
        let at = Rect::new(10, 10, 32, 32);
        let mut frame = |now, on| {
            s.frame(now, Reduce::Off);
            s.clear(Color::rgb(0, 0, 0));
            scene.speaking_ring(&mut s, "list", at, "ada", on);
            // The same person silent somewhere else does not disturb it.
            scene.speaking_ring(&mut s, "rail", Rect::new(200, 0, 32, 32), "ada", false);
            (pixel(&s, 26, 8), s.next_frame().is_some())
        };
        assert_eq!(frame(1000, false), ([0; 3], false));
        assert!(frame(1100, true).1);
        let (half, moving) = frame(1140, true);
        assert!(half != [0; 3] && moving);
        let (full, moving) = frame(1260, true);
        assert!(full > half && !moving);
        assert_eq!(frame(1300, false).0, full, "it leaves from where it is");
        assert_eq!(frame(1460, false), ([0; 3], false));
    }
}
