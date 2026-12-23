//! A call that goes on under the page of an invite to another instance. On
//! the web that page has a tab of its own, and the call's bar stays in the
//! first. Here it lies over the app, so it says itself who is still heard or
//! seen, and lets them end that without leaving it.
use super::*;
use crate::{alerts::line, shell::ellipsize_face};
use stellarr_client::voice::Controller;

/// All that the page has to know of the call behind it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallBehind {
    /// The channel, or the other person of a private call.
    name: String,
    private: bool,
    muted: bool,
    /// The microphone, then what the others see, in the page's language.
    says: String,
    /// The button that ends the latter, empty while they see nothing.
    stop: &'static str,
}
/// What the person asks of that call from the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallAsk {
    /// The microphone muted, or heard. What the button said when it was
    /// pressed, so a shortcut just before does not turn it round.
    Mute(bool),
    StopVideo,
}

impl CallBehind {
    fn of(v: &Controller) -> Option<Self> {
        let name = line(&v.rooms.get(v.current?)?.name, 200);
        let mut says: String = if v.muted {
            tr!(
                "Mikrofon jest wyciszony.",
                "Your microphone is muted.",
                "Ihr Mikrofon ist stummgeschaltet."
            )
            .into()
        } else if v.without_mic().is_some() {
            format!("{}.", web!("voice.microphoneNotWorking"))
        } else if !v.push_to_talk() {
            tr!(
                "Mikrofon jest włączony.",
                "Your microphone is on.",
                "Ihr Mikrofon ist eingeschaltet."
            )
            .into()
        } else if let Some(key) = v.keys.talk().map(|key| key.label()) {
            tr_fmt!(
                "Mikrofon działa tylko, gdy trzymasz {}.",
                "Your microphone works only while you hold {}.",
                "Ihr Mikrofon sendet nur, solange Sie {} gedrückt halten.",
                key
            )
        } else {
            tr!(
                "Brak klawisza mówienia, więc nic nie jest wysyłane.",
                "Push to talk has no key, so nothing is sent.",
                "Push-to-Talk hat keine Taste, daher wird nichts gesendet."
            )
            .into()
        };
        let (seen, stop) = match (v.seen(), v.sharing()) {
            (true, true) => (
                tr!(
                    " Kamera jest włączona i udostępniasz ekran.",
                    " Your camera is on and you are sharing your screen.",
                    " Ihre Kamera ist eingeschaltet und Sie teilen Ihren Bildschirm."
                ),
                tr!(
                    "Wyłącz kamerę i ekran",
                    "Stop camera and sharing",
                    "Kamera und Freigabe beenden"
                ),
            ),
            (true, false) => (
                tr!(
                    " Kamera jest włączona.",
                    " Your camera is on.",
                    " Ihre Kamera ist eingeschaltet."
                ),
                web!("voiceBar.cameraStop"),
            ),
            (false, true) => (
                tr!(
                    " Udostępniasz ekran.",
                    " You are sharing your screen.",
                    " Sie teilen Ihren Bildschirm."
                ),
                web!("shell.stopSharing"),
            ),
            (false, false) => ("", ""),
        };
        says.push_str(seen);
        Some(Self {
            name,
            private: v.direct().is_some(),
            muted: v.muted,
            says,
            stop,
        })
    }
    /// The page's line, where a name takes no more than a line `room` wide.
    fn words(&self, room: u32) -> String {
        let name = ellipsize_face(&self.name, Face::new(14, 400), room);
        if self.private {
            tr_fmt!(
                "Rozmowa z {} nadal trwa. {} „Dalej” ją kończy.",
                "Your call with {} is still going on. {} “Continue” ends it.",
                "Ihr Anruf mit {} läuft noch. {} „Weiter“ beendet ihn.",
                name,
                self.says
            )
        } else {
            tr_fmt!(
                "Nadal jesteś w rozmowie na kanale {}. {} „Dalej” ją kończy.",
                "You are still in the call in {}. {} “Continue” ends it.",
                "Sie sind noch im Anruf im Kanal {}. {} „Weiter“ beendet ihn.",
                name,
                self.says
            )
        }
    }
}

impl Login {
    /// Tells the page how the call behind it stands, if there is one.
    pub fn call_behind_is(&mut self, call: Option<CallBehind>) {
        if self.invited.call == call {
            return;
        }
        let came_or_went = self.invited.call.is_some() != call.is_some();
        self.invited.call = call;
        // A button that went must not leave the next Enter to the form, which
        // would end the app: the way back takes the keyboard instead.
        if let Some(id @ (Id::Mute | Id::StopVideo)) = self.focus.focused
            && self.rect(id).is_none()
        {
            self.focus.focused = Some(Id::Cancel)
        }
        if came_or_went {
            self.keep_in_sight()
        }
    }
    fn call_behind(&self) -> Option<&CallBehind> {
        self.invited.call.as_ref().filter(|_| self.over_app())
    }
    pub(super) fn call_line(&self, p: &mut Pen) {
        let Some(call) = self.call_behind() else {
            return;
        };
        p.checking(&call.words(p.w));
        p.space(12);
        let mut labels = [web!("voiceBar.mute"), web!("voiceBar.unmute")];
        if call.muted {
            labels.reverse()
        }
        let all = [(Id::Mute, labels), (Id::StopVideo, [call.stop; 2])];
        p.small_buttons(&all[..1 + usize::from(!call.stop.is_empty())], self.touch);
        p.space(24);
    }
    /// What one of its buttons asks for.
    pub(super) fn call_asks(&self, id: Id) -> Option<LoginAction> {
        let call = self.call_behind()?;
        Some(LoginAction::Call(match id {
            Id::Mute => CallAsk::Mute(!call.muted),
            _ => CallAsk::StopVideo,
        }))
    }
}

impl ChatScene {
    /// The call that goes on, for a page over the app.
    pub fn invite_call(&self) -> Option<CallBehind> {
        self.voice.as_ref().and_then(CallBehind::of)
    }
    /// Does what the page asked of the call.
    pub fn invite_call_asked(&mut self, ask: CallAsk) {
        let Some(v) = &mut self.voice else {
            return;
        };
        match ask {
            CallAsk::Mute(muted) if v.muted != muted => v.mute(),
            CallAsk::Mute(_) => {}
            CallAsk::StopVideo => {
                v.show_nothing();
                self.sync_stage_tiles()
            }
        }
    }
    /// The call's keys while a page lies over the app: the talk key and the
    /// two mutes. False for what is left to the page.
    pub fn invite_call_key(&mut self, event: &Event) -> bool {
        matches!(
            event,
            Event::Blur | Event::Key(Key::Talk(_) | Key::VoiceCommand(0 | 1))
        ) && self.call_key(event)
    }
}

#[cfg(test)]
mod tests;
