//! The voice settings by the web's controls: its sliders, with the web's
//! ends and steps, and its switches. The ladders and the devices are in
//! `devices`. Every change reaches a running call at once and is kept.
use super::*;

/// A slider of the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dial {
    /// The microphone's gain, in dB.
    Gain,
    Sensitivity,
    Volume,
    /// The equaliser's bands, in half dB.
    Warmth,
    Mud,
    Presence,
    Air,
    Compression,
    Soundboard,
}
impl Dial {
    /// The lowest and highest value, and the step between two.
    pub fn range(self) -> (i32, i32, i32) {
        match self {
            Self::Gain => (-12, 24, 1),
            Self::Warmth | Self::Mud | Self::Presence | Self::Air => (-24, 24, 1),
            _ => (0, 100, 5),
        }
    }
}
/// A switch of the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    Gate,
    Echo,
    Leveller,
}
impl Controller {
    pub fn dial(&self, dial: Dial) -> i32 {
        let t = &self.routes.tuning;
        i32::from(match dial {
            Dial::Gain => t.input_gain_db,
            Dial::Warmth => t.eq[0],
            Dial::Mud => t.eq[1],
            Dial::Presence => t.eq[2],
            Dial::Air => t.eq[3],
            Dial::Sensitivity => return i32::from(t.vad_sensitivity),
            Dial::Volume => return i32::from(t.output_volume),
            Dial::Compression => return i32::from(t.compression),
            Dial::Soundboard => return i32::from(self.board_level),
        })
    }
    /// How loud the call plays, in percent.
    pub fn volume(&self) -> u8 {
        self.routes.tuning.output_volume
    }
    /// Moves a slider. The equaliser and the compression belong to one's own
    /// profile, and moving them chooses it.
    pub fn set_dial(&mut self, dial: Dial, value: i32) {
        let (min, max, _) = dial.range();
        let value = value.clamp(min, max);
        let (level, step) = (value as u8, value as i8);
        let t = &mut self.routes.tuning;
        let band = match dial {
            Dial::Gain => {
                t.input_gain_db = step;
                None
            }
            Dial::Sensitivity => {
                t.vad_sensitivity = level;
                None
            }
            Dial::Volume => {
                t.output_volume = level;
                None
            }
            Dial::Soundboard => return self.set_board_volume(level),
            Dial::Compression => {
                (t.profile, t.compression) = (4, level);
                None
            }
            Dial::Warmth => Some(0),
            Dial::Mud => Some(1),
            Dial::Presence => Some(2),
            Dial::Air => Some(3),
        };
        if let Some(band) = band {
            (t.profile, t.eq[band]) = (4, step);
        }
        self.send();
    }
    pub fn switched(&self, switch: Switch) -> bool {
        let t = &self.routes.tuning;
        match switch {
            Switch::Gate => t.input_gate,
            Switch::Echo => t.echo_cancellation,
            Switch::Leveller => t.auto_gain_control,
        }
    }
    pub fn flip(&mut self, switch: Switch) {
        let t = &mut self.routes.tuning;
        let on = match switch {
            Switch::Gate => &mut t.input_gate,
            Switch::Echo => &mut t.echo_cancellation,
            Switch::Leveller => &mut t.auto_gain_control,
        };
        *on = !*on;
        self.send();
    }
    /// Push to talk, or voice activity.
    pub fn set_push_to_talk(&mut self, on: bool) {
        if on != self.routes.ptt {
            self.toggle_talk_mode();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slider_moved_in_a_call_reaches_it_and_ones_own_curve_starts_from_the_profile() {
        let room = Channel {
            id: "1".into(),
            name: "r".into(),
        };
        let (mut v, rx) = fresh_controller(vec![room], HashMap::new());
        v.select(Some(0));
        v.set_dial(Dial::Gain, 99);
        v.flip(Switch::Gate);
        let tuning = |rx: &Receiver| rx.borrow().as_ref().unwrap().routes.tuning;
        assert_eq!(
            (tuning(&rx).input_gain_db, tuning(&rx).input_gate),
            (24, false)
        );
        // From the studio's curve, one band moved.
        v.choose(9, 2);
        v.set_dial(Dial::Mud, 4);
        assert_eq!((v.choice(9), tuning(&rx).eq), (4, [7, 4, 10, 6]));
        assert_eq!(v.dial(Dial::Compression), 65);
    }
}
