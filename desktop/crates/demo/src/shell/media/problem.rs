//! What went wrong with the call and the way out of it, as the web's
//! `VoiceProblemNotice` on its `ErrorNotice`: a danger-tinted card with the
//! cause's glyph, a title, the sentence and its actions, the first one
//! primary. The dock and the call view place it in a width they choose.
use super::*;
use crate::lines::pretty;
use stellarr_client::voice::{
    Controller,
    problem::{Kind, Problem, Seat},
};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::FAST;
use stellarr_ui::text::{Face, LineBox};

/// `.error-notice-copy strong` and `.error-notice-action`.
fn title_face() -> Face {
    Face::new(13, 600)
}
fn action_face() -> Face {
    Face::new(12, 550)
}

/// A way out of a problem: one of the notice's buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Fix {
    /// Starts the camera or share that failed again.
    Retry,
    /// Joins the room a broken microphone ended.
    Rejoin,
    /// Joins the room a lost link ended.
    Reconnect,
    Settings,
    /// Puts the call's diagnostics on the clipboard for whoever runs the server.
    Copy,
    /// Puts the notice away in the dock, where it waits while the call's
    /// room is not on screen. In the room it goes with the room, as the web's.
    Close,
}

/// The notice laid out in a width: its card, the copy's lines and the buttons.
pub(crate) struct Notice {
    pub card: Rect,
    glyph: Rect,
    title: Vec<String>,
    lines: Vec<String>,
    copy: (i32, i32),
    pub buttons: Vec<(Fix, Rect, &'static str)>,
}

/// The actions for a problem, in the web's order.
pub(crate) fn fixes(v: &Controller, p: &Problem) -> Vec<Fix> {
    let mut list = match p.kind {
        Kind::Camera if v.camera() => vec![Fix::Settings],
        Kind::Screen if v.sharing() => vec![Fix::Settings],
        Kind::Camera | Kind::Screen => vec![Fix::Retry, Fix::Settings],
        Kind::Mic if p.seat.is_some() => vec![Fix::Rejoin, Fix::Settings],
        Kind::Mic => vec![Fix::Settings],
        Kind::Signaling | Kind::Transport | Kind::Unheard if p.seat.is_some() => {
            vec![Fix::Reconnect, Fix::Copy]
        }
        Kind::Signaling | Kind::Transport | Kind::Unheard => vec![Fix::Copy],
        Kind::Replaced | Kind::Kicked | Kind::Revoked | Kind::Encryption => vec![],
    };
    list.push(Fix::Close);
    list
}

pub(crate) fn title(kind: Kind) -> &'static str {
    match kind {
        Kind::Mic => web!("voiceError.titleMic"),
        Kind::Signaling => web!("voiceError.titleSignaling"),
        Kind::Transport | Kind::Unheard => web!("voiceError.titleTransport"),
        Kind::Replaced => web!("voiceError.titleSessionReplaced"),
        Kind::Kicked => web!("voiceError.titleChannelKicked"),
        Kind::Revoked => web!("voiceError.titleChannelAccessRevoked"),
        Kind::Camera => web!("voiceError.titleCamera"),
        Kind::Screen => web!("voiceError.titleScreenShare"),
        Kind::Encryption => web!("voiceError.titleEncryption"),
    }
}

/// The sentence: the worker's own when it names the cause, else the kind's.
pub(crate) fn message(p: &Problem) -> &'static str {
    if p.specific() {
        return language::worker_message(p.message);
    }
    match p.kind {
        Kind::Mic => web!("voiceError.micUnavailable"),
        Kind::Transport => web!("voiceError.transport"),
        Kind::Unheard => web!("voiceClient.incomingAudioMissing"),
        Kind::Replaced => web!("voiceError.sessionReplaced"),
        Kind::Kicked => web!("voiceError.channelKicked"),
        Kind::Revoked => web!("voiceError.channelAccessRevoked"),
        Kind::Camera => web!("voiceError.camera"),
        Kind::Screen => web!("voiceError.screenShare"),
        Kind::Encryption => web!("voiceError.encryption"),
        Kind::Signaling => web!("voiceError.signaling"),
    }
}

fn glyph(kind: Kind) -> &'static str {
    match kind {
        Kind::Camera => "camera",
        Kind::Mic => "micSlash",
        Kind::Screen => "screencast",
        Kind::Replaced => "phoneX",
        _ => "wifi",
    }
}

/// The diagnostics the web copies for the host, from what this side knows.
pub(crate) fn diagnostics(v: &Controller, p: &Problem) -> String {
    let kind = match p.kind {
        Kind::Mic if p.denied() => "mic-denied",
        Kind::Mic => "mic-unavailable",
        Kind::Signaling => "signaling",
        Kind::Transport => "transport",
        Kind::Unheard => "incoming-audio",
        Kind::Replaced => "session-replaced",
        Kind::Kicked => "channel-kicked",
        Kind::Revoked => "channel-access-revoked",
        Kind::Camera => "camera",
        Kind::Screen => "screen-share",
        Kind::Encryption => "encryption",
    };
    let connection = if v.reconnecting() {
        "reconnecting"
    } else if v.connected {
        "connected"
    } else if v.current.is_some() {
        "connecting"
    } else {
        "failed"
    };
    let (rtt, loss) = v
        .link_reading()
        .map_or(("null".into(), "null".into()), |(r, l)| {
            (format!("{}", r.round()), format!("{l:.3}"))
        });
    let quoted = |text: &str| format!("{text:?}");
    format!(
        "{{\n  \"app\": \"Stellarr Desktop\",\n  \"platform\": {},\n  \"problem\": \"{kind}\",\n  \"message\": {},\n  \"connection\": \"{connection}\",\n  \"rttMs\": {rtt},\n  \"lossFraction\": {loss}\n}}",
        quoted(std::env::consts::OS),
        quoted(p.message),
    )
}

impl Fix {
    pub(crate) fn label(self, p: &Problem, copied: bool) -> &'static str {
        match self {
            Fix::Retry => web!("room.retry"),
            Fix::Rejoin => web!("room.joinAgain"),
            Fix::Reconnect => web!("room.reconnect"),
            Fix::Settings => match p.kind {
                Kind::Camera => web!("room.cameraSettings"),
                Kind::Screen => web!("room.qualitySettings"),
                _ => web!("room.micSettings"),
            },
            Fix::Copy if copied => web!("voiceError.diagnosticsCopied"),
            Fix::Copy => web!("voiceError.copyDiagnostics"),
            Fix::Close => web!("common.close"),
        }
    }
}

impl ChatScene {
    /// The notice for `p` at `x, y` in `w`: 12 px padding, a 32 px glyph
    /// centred on the copy, then the buttons beside the copy or, when that
    /// would leave it under 180 px, below it from the copy's edge, wrapping
    /// as the web's narrow rule does. `closes` gives it a cross.
    pub(crate) fn problem_layout(
        &self,
        v: &Controller,
        p: &Problem,
        (x, y): (i32, i32),
        w: u32,
        closes: bool,
    ) -> Notice {
        let pad = 12;
        let tall: i32 = if self.shell.coarse { 44 } else { 32 };
        let copied = self.shell.pop.copied;
        let actions: Vec<(Fix, &'static str, i32)> = fixes(v, p)
            .into_iter()
            .filter(|f| *f != Fix::Close)
            .map(|f| {
                let text = f.label(p, copied);
                (f, text, action_face().width(text) as i32 + 20)
            })
            .collect();
        let close = 24;
        let left = x + pad + 32 + 12;
        let end = x + w as i32 - pad - if closes { close + 6 } else { 0 };
        let beside: i32 = actions.iter().map(|a| a.2 + 6).sum();
        let side = !actions.is_empty() && end - left - beside >= 180;
        let span = ((if side { end - beside } else { end }) - left).max(40) as u32;
        let title: Vec<String> = title_face()
            .wrap_strictly(title(p.kind), span)
            .map(str::to_owned)
            .collect();
        let lines: Vec<String> = pretty(Face::regular(13), message(p), span)
            .into_iter()
            .map(str::to_owned)
            .collect();
        let text_h = title.len() as i32 * 18 + 2 + lines.len() as i32 * 20;
        let row = text_h.max(32).max(if side { tall } else { 0 });
        let mut buttons = vec![];
        if side {
            let mut at = end;
            for (f, text, bw) in actions.iter().rev() {
                at -= bw;
                let b = Rect::new(at, y + pad + (row - tall) / 2, *bw as u32, tall as u32);
                buttons.insert(0, (*f, b, *text));
                at -= 6;
            }
        } else {
            let row_end = x + w as i32 - pad;
            let (mut at, mut top) = (left, y + pad + row + 12);
            for (f, text, bw) in actions {
                let bw = bw.min(row_end - left);
                if at > left && at + bw > row_end {
                    at = left;
                    top += tall + 6;
                }
                buttons.push((f, Rect::new(at, top, bw as u32, tall as u32), text));
                at += bw + 6;
            }
        }
        let bottom = buttons.last().map_or(y + pad + row, |(_, b, _)| {
            (b.y + b.height as i32).max(y + pad + row)
        });
        if closes {
            buttons.push((
                Fix::Close,
                Rect::new(
                    x + w as i32 - pad - close + 4,
                    y + 8,
                    close as u32,
                    close as u32,
                ),
                Fix::Close.label(p, copied),
            ));
        }
        Notice {
            card: Rect::new(x, y, w, (bottom + pad - y) as u32),
            glyph: Rect::new(x + pad, y + pad + (row - 32) / 2, 32, 32),
            title,
            lines,
            copy: (left, y + pad + (row - text_h) / 2),
            buttons,
        }
    }
    /// The notice in the call's room, over the stage and the bar's width:
    /// `.voice-problem-slot`. One about a call taken over on another device
    /// stands in the middle of the room, and the stage does not make way.
    pub(super) fn room_problem(&self, v: &Controller) -> Option<Notice> {
        let p = v.problem.as_ref().filter(|_| !self.screen_full())?;
        let r = self.stage_rect();
        let phone = self.geometry.w < 768;
        let centred = p.kind == Kind::Replaced;
        let side = if phone { 12 } else { 20 };
        let w = r.width.checked_sub(2 * side).filter(|w| *w > 40)?;
        let at = |y| self.problem_layout(v, p, (r.x + side as i32, y), w, false);
        let top = r.y + if phone { 10 } else { 12 };
        let n = at(top);
        if !centred {
            return Some(n);
        }
        let spare = r.height as i32 - n.card.height as i32;
        Some(at(r.y + (spare / 2).max(side as i32)))
    }
    /// How far down the notice pushes the stage.
    pub(super) fn problem_inset(&self, v: &Controller) -> u32 {
        match (&v.problem, self.room_problem(v)) {
            (Some(p), Some(n)) if p.kind != Kind::Replaced => {
                (n.card.y - self.stage_rect().y) as u32 + n.card.height
            }
            _ => 0,
        }
    }
    pub(crate) fn paint_problem(
        &self,
        s: &mut Surface,
        p: &Problem,
        n: &Notice,
        hover: Option<Control>,
        focus: Option<Control>,
    ) {
        let tones = &self.appearance.tones;
        s.rounded(n.card, 10, tones.danger_soft);
        s.border(n.card, 10, 1, tones.danger_line);
        s.rounded(n.glyph, 8, OVER);
        icon(s, glyph(p.kind), n.glyph.x + 7, n.glyph.y + 7, 18, RED);
        let (x, mut y) = n.copy;
        let end = n.card.x + n.card.width as i32 - 12;
        for line in &n.title {
            crate::view::label_face(s, x, y + 1, end, line, title_face(), RED);
            y += 18;
        }
        y += 2;
        for line in &n.lines {
            label(s, x, y + 1, end, line, 13, INK);
            y += 20;
        }
        for (i, (f, b, text)) in n.buttons.iter().enumerate() {
            let c = Control::Call(Call::Fix(*f));
            let control = Some(c);
            let hot = hover == control;
            // The dock and the room each have a notice of their own.
            let id = (super::bar::button(c), n.card.width);
            let mut b = *b;
            if *f == Fix::Close {
                let fill = if hot { OVER } else { Color::default() };
                let fill = s.ease("call notice fill", id, fill, FAST);
                let ink = s.ease("call notice ink", id, if hot { INK } else { DIM }, FAST);
                s.rounded(b, 6, fill);
                icon(s, "x", b.x + 5, b.y + 5, 14, ink);
            } else {
                let held = hot && (self.voice_press == control || self.focus.pressed == control);
                let line = match i {
                    _ if hot => tones.line_strong,
                    0 => tones.danger_line,
                    _ => LINE,
                };
                let ink = if i == 0 || hot { INK } else { BODY };
                let fill = if hot && !held { OVER } else { PANEL };
                let fill = s.ease("call notice fill", id, fill, FAST);
                let line = s.ease("call notice line", id, line, FAST);
                let ink = s.ease("call notice ink", id, ink, FAST);
                b = super::tiles::standing(s, id, held, (b, 2, 6), tones.neutral_edge);
                s.rounded(b, 6, fill);
                s.border(b, 6, 1, line);
                let face = action_face();
                let tw = face.width(text) as i32;
                let text = super::dock::ellipsize_face(text, face, b.width.saturating_sub(20));
                crate::view::label_face(
                    s,
                    b.x + ((b.width as i32 - tw) / 2).max(10),
                    LineBox::centred(12, b.y, b.height),
                    b.x + b.width as i32 - 8,
                    &text,
                    face,
                    ink,
                );
            }
            if focus == control {
                s.border(b, 6, 1, LILAC);
            }
        }
    }
    /// Pressing one of the notice's buttons.
    pub(crate) fn problem_action(&mut self, fix: Fix) {
        let Some(v) = self.voice.as_mut() else { return };
        let Some(p) = v.problem.clone() else { return };
        self.shell.pop.copied &= fix == Fix::Copy;
        match fix {
            Fix::Close => v.dismiss(),
            // As the web's: a call that stands is repaired as it is, and a
            // private one that ended decides anew how it is protected.
            Fix::Rejoin | Fix::Reconnect => match &p.seat {
                Some(Seat::Direct { id, .. }) if v.current.is_none() => self.call_again(id),
                _ => {
                    v.rejoin();
                    self.open_call_view();
                }
            },
            Fix::Retry => self.call_action(if p.kind == Kind::Camera {
                Call::Camera
            } else {
                Call::Screen
            }),
            Fix::Settings => self.more_settings(),
            Fix::Copy => {
                self.action = Some(Action::Copy(diagnostics(v, &p)));
                self.shell.pop.copied = true;
            }
        }
        // The dock grows and shrinks with the notice and its words.
        self.relayout();
    }
}

#[cfg(test)]
mod tests {
    use super::super::dock::tests::call;
    use super::*;
    use stellarr_client::voice::Update;

    #[test]
    fn voice_problem_offers_the_web_actions_for_each_kind() {
        let mut scene = call(1280, 800);
        let v = scene.voice.as_mut().unwrap();
        v.update(Update::Failed(1, "Połączenie głosowe zostało zakończone."));
        let v = scene.voice.as_ref().unwrap();
        let p = v.problem.clone().unwrap();
        assert_eq!(p.kind, Kind::Transport);
        assert_eq!(fixes(v, &p), [Fix::Reconnect, Fix::Copy, Fix::Close]);
        assert_eq!(message(&p), web!("voiceError.transport"));
        let kicked = Problem {
            kind: Kind::Kicked,
            ..p.clone()
        };
        assert_eq!(fixes(v, &kicked), [Fix::Close]);
        let camera = Problem {
            kind: Kind::Camera,
            seat: None,
            ..p.clone()
        };
        assert_eq!(fixes(v, &camera), [Fix::Retry, Fix::Settings, Fix::Close]);
        let report = diagnostics(v, &p);
        assert!(report.contains("\"problem\": \"transport\"") && report.contains("failed"));
    }

    /// The server gives the seat back only on its next connection: the line
    /// goes on saying that the call tries, and the notice joins it anew.
    #[test]
    fn a_seat_that_is_refused_says_so_beside_the_docks_line() {
        let mut scene = call(1280, 800);
        scene.voice_update(Update::Reconnecting(1, true));
        assert!(scene.voice.as_ref().unwrap().problem.is_none());
        scene.voice_update(Update::RejoinFailed(1));
        let v = scene.voice.as_ref().unwrap();
        let p = v.problem.clone().unwrap();
        assert_eq!(fixes(v, &p), [Fix::Reconnect, Fix::Copy, Fix::Close]);
        assert!(diagnostics(v, &p).contains("\"connection\": \"reconnecting\""));
        let line = super::super::dock::headline(v).map(|(text, _)| text);
        assert_eq!(line, Some(web!("shell.voiceReconnecting")));
        assert!(scene.dock_problem(0).is_some());
    }

    #[test]
    fn missing_sound_reads_as_the_webs_notice() {
        let mut scene = call(1280, 800);
        scene.voice_update(Update::Unheard(1, true));
        let v = scene.voice.as_ref().unwrap();
        let p = v.problem.clone().unwrap();
        assert_eq!(fixes(v, &p), [Fix::Reconnect, Fix::Copy, Fix::Close]);
        assert_eq!(title(p.kind), web!("voiceError.titleTransport"));
        assert_eq!(message(&p), web!("voiceClient.incomingAudioMissing"));
        assert_eq!(glyph(p.kind), "wifi");
        assert!(diagnostics(v, &p).contains("\"problem\": \"incoming-audio\""));
        // The dock says so too, and goes on once the notice is put away.
        let degraded = Some(web!("shell.voiceDegraded"));
        let said = |scene: &ChatScene| {
            super::super::dock::headline(scene.voice.as_ref().unwrap()).map(|(text, _)| text)
        };
        assert_eq!(said(&scene), degraded);
        scene.problem_action(Fix::Close);
        scene.voice_update(Update::Unheard(1, true));
        assert!(scene.voice.as_ref().unwrap().problem.is_none() && said(&scene) == degraded);
        scene.voice_update(Update::Unheard(1, false));
        assert_eq!(said(&scene), None);
    }

    #[test]
    fn voice_problem_keeps_its_copy_and_buttons_inside_the_card() {
        let mut scene = call(1280, 800);
        let v = scene.voice.as_mut().unwrap();
        v.update(Update::Failed(
            1,
            "Nie udało się połączyć z kanałem głosowym.",
        ));
        let v = scene.voice.as_ref().unwrap();
        let p = v.problem.clone().unwrap();
        for w in [216, 320, 760] {
            let n = scene.problem_layout(v, &p, (10, 20), w, true);
            let inside = |b: Rect| {
                b.x >= n.card.x
                    && b.y >= n.card.y
                    && b.x + b.width as i32 <= n.card.x + n.card.width as i32
                    && b.y + b.height as i32 <= n.card.y + n.card.height as i32
            };
            assert!(n.buttons.iter().all(|(_, b, _)| inside(*b)), "{w}");
            assert_eq!(n.buttons.len(), 3);
            // Wide, the actions sit beside the copy; narrow, under it.
            let reconnect = n.buttons[0].1;
            assert_eq!(reconnect.y < n.copy.1 + 18, w == 760, "{w}");
        }
        // Copying diagnostics says so on its own button.
        scene.problem_action(Fix::Copy);
        assert!(matches!(scene.take_action(), Some(Action::Copy(_))));
        assert!(scene.shell.pop.copied);
        scene.problem_action(Fix::Close);
        assert!(scene.voice.as_ref().unwrap().problem.is_none());
    }
}
