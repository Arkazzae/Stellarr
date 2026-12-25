//! The call in progress above the account row, as on the web: who else is in
//! it, where, how it goes, then the controls in the bar's two groups. Your
//! own activity's row stands over it (`chat_ops::activities::rail`). Below
//! 768 px it sits in the drawer with the rail, and the conversation keeps
//! its full height, as the web's does. The messages rail has the same
//! footer, painted here too: whichever rail is on screen holds it.
use super::menus::Menu;
use super::*;
use stellarr_client::voice::{Controller, Quality, problem::Seat};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{BASE, Calm, FAST, Keyframes, Pose, STANDARD, Timing};
use stellarr_ui::text::{Face, LineBox};

/// One control of the dock or the call's bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Call {
    Mic,
    Sound,
    Camera,
    Screen,
    Board,
    Hang,
    /// The status line while it is the way back to the call's own view.
    Status,
    /// The clock in that line, of which a pointer learns how the link is. It
    /// takes no press.
    Clock,
    /// A caret or More: opens or closes that panel.
    Menu(Menu),
    /// A row of a quality panel; see `menus::pick`.
    Pick(u8),
    /// One of More's actions.
    More(u8),
    /// A panel's way out to the full settings.
    Footer,
    /// An open panel's background, which takes the click so nothing under it does.
    Pop,
    /// One of the problem notice's buttons.
    Fix(super::problem::Fix),
    /// The web's invite button, first at the bar's right end.
    Invite,
}
/// `.ds-time`, but for its accent tone.
const CLOCK: Face = Face::new(12, 400).tabular();
/// The dock while the call's view is up, which has its controls: its top
/// line and the status line in 10 px of padding.
const LINE_ONLY: u32 = 53;
const LINE_ONLY_COARSE: u32 = 65;
/// With the groups 10 px below the status line: 34 px tall, or for a finger
/// two of 50 with 8 px between them.
const DOCK: u32 = 97;
const DOCK_COARSE: u32 = 183;
/// How the hang-up button sinks onto its edge.
const SINK: Timing = Timing::new(100, STANDARD);
/// `viewIn var(--dur-slow) var(--ease-standard)`: the dock as a call starts.
const DOCK_IN: Keyframes<Pose> = Keyframes::new(
    200,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 6.)), (1., Pose::REST)],
);

/// The call's clock, read once per tick so painting never asks the time.
#[derive(Default)]
pub(crate) struct Clock {
    since: Option<u64>,
    seconds: u64,
    next: Option<u64>,
}
/// How the status line words the call: waiting, a warning, a failure or your own share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Busy,
    Warn,
    Bad,
    Acc,
}

impl Control {
    /// Whether it only has the pointer: a panel's ground, which takes the
    /// press from what is under it, or plain words that say more. No stop
    /// for the keyboard, and nothing a reader could press.
    pub(crate) fn rests(self) -> bool {
        matches!(self, Control::Call(Call::Pop | Call::Clock))
    }
}
impl Call {
    /// The control's name for a screen reader, as the web's `aria-label`.
    pub(crate) fn label(self, v: &Controller) -> &'static str {
        match self {
            Call::Mic => web!("voice.microphone"),
            Call::Sound => web!("shell.muteSound"),
            Call::Camera if v.camera_pending() => web!("voiceBar.cameraStarting"),
            Call::Camera if v.camera() => web!("voiceBar.cameraStop"),
            Call::Camera => web!("voiceBar.cameraStart"),
            Call::Screen => web!("voiceBar.shareScreen"),
            Call::Board => web!("voice.soundboard"),
            Call::Hang => web!("voiceBar.disconnect"),
            Call::Status => web!("shell.returnToChannel"),
            Call::Menu(m) => m.label(),
            Call::Pick(id) => super::menus::pick_label(id),
            Call::More(id) => super::menus::action_label(id),
            Call::Footer => web!("voiceBar.moreSoundSettings"),
            Call::Pop | Call::Clock => "",
            Call::Fix(f) => v.problem.as_ref().map_or("", |p| f.label(p, false)),
            Call::Invite => web!("voiceBar.inviteChannel"),
        }
    }
    /// The web's `title` of a dock's button: what a press does now.
    pub(crate) fn title(self, v: &Controller) -> Option<String> {
        Some(match self {
            Call::Mic => mic_title(v),
            Call::Sound if v.deaf => web!("shell.unmuteSound").into(),
            Call::Camera if !v.camera_supported() => no_camera().into(),
            Call::Screen if v.sharing() => web!("shell.stopSharing").into(),
            Call::Sound
            | Call::Camera
            | Call::Screen
            | Call::Board
            | Call::Hang
            | Call::Menu(_) => self.label(v).into(),
            _ => return None,
        })
    }
    /// What a reader hears after the name: the `title` where it says more.
    pub(crate) fn about(self, v: &Controller) -> Option<String> {
        self.title(v).filter(|title| title != self.label(v))
    }
    /// Whether it is pressed. `Mic` and `Sound` are while they are off, as on
    /// the web.
    pub(crate) fn pressed(self, v: &Controller) -> Option<bool> {
        Some(match self {
            Call::Mic => v.silent(),
            Call::Sound => v.deaf,
            Call::Camera => v.camera(),
            Call::Screen => v.sharing(),
            _ => return None,
        })
    }
}
/// Why the camera's button does nothing. The web's
/// `voiceBar.cameraUnsupported` speaks of the browser.
pub(super) fn no_camera() -> &'static str {
    tr!(
        "Ten system nie udostępnia kamery dla rozmów.",
        "This system does not provide a camera for calls.",
        "Dieses System bietet keine Kamera für Anrufe."
    )
}
/// What pressing the microphone does. Without one it mutes nothing, and
/// looks for one again.
pub(crate) fn mic_action(v: &Controller) -> &'static str {
    if v.without_mic().is_some() {
        web!("voiceBar.micMissing")
    } else if v.muted {
        web!("voiceBar.unmute")
    } else {
        web!("voiceBar.mute")
    }
}
/// The same, and how the microphone is held open by a key.
fn mic_title(v: &Controller) -> String {
    let action = mic_action(v);
    if !v.push_to_talk() || v.without_mic().is_some() {
        action.into()
    } else if let Some(key) = v.keys.talk().map(|k| k.label()) {
        tr_fmt!(
            "{action}. Naciśnij i mów: przytrzymaj {key}",
            "{action}. Push to talk: hold {key}",
            "{action}. Push-to-Talk: {key} gedrückt halten"
        )
    } else {
        tr_fmt!(
            "{action}. Brak klawisza mówienia, więc nic nie jest wysyłane",
            "{action}. Push to talk has no key, so nothing is sent",
            "{action}. Push-to-Talk hat keine Taste, daher wird nichts gesendet"
        )
    }
}

/// Your screen is out, over a connection that works.
fn screen_out(v: &Controller) -> bool {
    v.connected && !v.reconnecting() && v.sharing()
}
/// Why the call is not up, said in place of its time in the dock and in a
/// private call's room.
pub(super) fn not_up(v: &Controller) -> Option<(&'static str, Tone)> {
    if v.media_lost() || v.lost().is_some() {
        Some((web!("shell.voiceFailed"), Tone::Bad))
    } else if v.reconnecting() {
        Some((web!("shell.voiceReconnecting"), Tone::Warn))
    } else if v.waits_for_microphone() {
        Some((web!("shell.voiceRequestingMic"), Tone::Busy))
    } else if !v.connected {
        Some((web!("shell.voiceConnecting"), Tone::Busy))
    } else {
        None
    }
}
/// What the status says in place of the clock, if anything.
pub(crate) fn headline(v: &Controller) -> Option<(&'static str, Tone)> {
    if screen_out(v) {
        Some((web!("shell.voiceScreen"), Tone::Acc))
    } else if let Some(state) = not_up(v) {
        Some(state)
    } else if v.unsteady() || v.unheard() {
        Some((web!("shell.voiceDegraded"), Tone::Warn))
    } else if v.direct().is_some() && !super::call::peer_joined(v) {
        Some((web!("dm.calling"), Tone::Busy))
    } else {
        None
    }
}

/// The call's channel, or the words for a private one: who it is with.
pub(super) fn call_name(v: &Controller) -> String {
    let name: &str = match (v.place(), v.lost()) {
        (Some(i), _) if v.direct().is_none() => return v.rooms[i].name.clone(),
        (Some(i), _) => &v.rooms[i].name,
        (None, Some(Seat::Direct { name, .. })) => name,
        _ => return String::new(),
    };
    language::filled(web_form!("dm.callWith"), &[("name", name)])
}
/// The others in the call and whether each is heard now. The other side of a
/// private one is among them from the start: while it connects and rings,
/// and after it failed.
fn others<'a>(v: &'a Controller, me: &str) -> Vec<(&'a str, bool)> {
    let here = v.participants().iter().filter(|m| m.user_id != me);
    let here = here.map(|m| (m.user_id.as_str(), !m.muted && v.speaking(&m.user_id)));
    let mut others: Vec<_> = here.collect();
    let peer = v.peer().or(match v.lost() {
        Some(Seat::Direct { peer, .. }) => Some(peer.as_str()),
        _ => None,
    });
    if let Some(peer) = peer.filter(|p| others.iter().all(|o| o.0 != *p)) {
        others.insert(0, (peer, false));
    }
    others
}

/// The link's quality and round trip, for a pointer on the clock and for a
/// screen reader: the line itself says words only when something is wrong.
/// None while it says that the call is not up, or that your screen is out.
pub(crate) fn link_words(v: &Controller) -> Option<String> {
    if not_up(v).is_some() || v.sharing() {
        return None;
    }
    let quality = match v.link_quality() {
        Quality::Unknown => None,
        Quality::Good => Some(web!("shell.voiceQualityGood")),
        Quality::Fair => Some(web!("shell.voiceQualityFair")),
        Quality::Poor => Some(web!("shell.voiceQualityPoor")),
    };
    Some(match quality.zip(v.link_reading()) {
        Some((quality, (rtt, _))) => tr_fmt!(
            "Jakość połączenia: {}, opóźnienie {} ms.",
            "Connection quality: {}, latency {} ms.",
            "Verbindungsqualität: {}, Latenz: {} ms.",
            quality,
            rtt.round()
        ),
        None => web!("shell.voiceQualityMeasuringDetail").into(),
    })
}

/// The text cut to `space` with an ellipsis, or nothing when not even that fits.
pub(crate) fn ellipsize(text: &str, size: u32, space: u32) -> String {
    ellipsize_face(text, Face::regular(size), space)
}
/// `ellipsize` measured in another weight.
pub(crate) fn ellipsize_face(text: &str, face: Face, space: u32) -> String {
    if face.width(text) <= space {
        return text.into();
    }
    match face.cut(text, i64::from(space) << 6) {
        0 => String::new(),
        end => format!("{}…", &text[..end]),
    }
}
/// The talk key as a legend shows it, or that none is chosen yet.
#[cfg(test)]
pub(crate) fn talk_key(v: &Controller) -> String {
    v.keys
        .talk()
        .map_or_else(|| web!("keybinds.unassigned").into(), |k| k.label())
}
/// Minutes and seconds, as the web's `CallClock`.
pub(crate) fn clock(seconds: u64) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

impl ChatScene {
    pub(super) fn live_call(&self) -> Option<&Controller> {
        self.voice.as_ref().filter(|v| v.current.is_some())
    }
    /// The call the dock and the bar are about: the one running, or the one
    /// a failure on this side ended, whose controls stay until you leave.
    pub(crate) fn kept_call(&self) -> Option<&Controller> {
        let kept = |v: &&Controller| v.current.is_some() || v.lost().is_some();
        self.voice.as_ref().filter(kept)
    }
    /// Whether the rail holding the footer is on screen at a window width:
    /// the messages rail (`dm`) beside or in its drawer, or the server rail,
    /// in its drawer below 768 px.
    pub(crate) fn footer_shown_at(&self, w: u32, dm: bool) -> bool {
        if dm {
            self.dm_rail_shown()
        } else {
            w >= 768 || self.shell.drawer
        }
    }
    /// The left edge and width of the rail the footer stands in.
    pub(crate) fn footer_span(&self, dm: bool) -> (i32, u32) {
        if dm {
            self.dm_rail_span()
        } else {
            (self.geometry.rail.x, self.geometry.rail.width)
        }
    }
    /// The footer's top, under the rail's list: the server rail's list
    /// keeps its height without it, the messages rail's gives it up live.
    pub(crate) fn footer_top(&self) -> i32 {
        if self.social.open {
            self.dm_footer_bottom() - self.footer_height() as i32
        } else {
            let r = self.geometry.rail;
            r.y + r.height as i32
        }
    }
    /// The height of a rail's dock while the rail is on screen: a waiting
    /// problem's notice, then the call.
    fn dock_tall(&self, dm: bool) -> u32 {
        if self.kept_call().is_none() {
            self.problem_height_at(dm)
        } else {
            let call = match (self.stage_shown(), self.shell.coarse) {
                (true, false) => LINE_ONLY,
                (true, true) => LINE_ONLY_COARSE,
                (false, false) => DOCK,
                (false, true) => DOCK_COARSE,
            };
            call + self.problem_height_at(dm)
        }
    }
    /// The problem notice in the dock, laid out at its top in the rail's width.
    pub(super) fn dock_problem(&self, y: i32) -> Option<super::problem::Notice> {
        self.dock_problem_at(self.social.open, y)
    }
    fn dock_problem_at(&self, dm: bool, y: i32) -> Option<super::problem::Notice> {
        // The call's room has it while it is on screen, and has it to itself
        // where the dock's line says that the call is down: the channel's row
        // in the rail leads there.
        let v = self.voice.as_ref().filter(|_| !self.stage_shown())?;
        if v.media_lost() || matches!(v.lost(), Some(Seat::Room(_))) || self.trouble_over() {
            return None;
        }
        let p = v.problem.as_ref()?;
        let (x, width) = self.footer_span(dm);
        (width > 40).then(|| self.problem_layout(v, p, (x + 8, y + 8), width - 16))
    }
    fn problem_height_at(&self, dm: bool) -> u32 {
        self.dock_problem_at(dm, 0).map_or(0, |n| n.card.height + 8)
    }
    /// The dock's height now, nothing while its rail is out of sight.
    pub(crate) fn dock_height(&self) -> u32 {
        let dm = self.social.open;
        if self.footer_shown_at(self.geometry.w, dm) {
            self.dock_tall(dm)
        } else {
            0
        }
    }
    /// The room the server rail keeps for its footer, in its drawer too
    /// while that is shut, so that nothing in it moves as it slides away.
    pub(crate) fn rail_foot(&self) -> u32 {
        self.rail_update_tall() + self.rail_activity_tall() + self.dock_tall(false)
    }
    /// The footer of the rail on screen, over the account row: a new
    /// version's row, your own activity's, then the call's dock, the last two
    /// as the web's footer stacks them.
    pub(crate) fn footer_height(&self) -> u32 {
        self.rail_update_height() + self.rail_activity_height() + self.dock_height()
    }
    pub(super) fn dock_rect(&self) -> Rect {
        let dm = self.social.open;
        let (x, width) = self.footer_span(dm);
        let over = self.rail_update_height() + self.rail_activity_height();
        let top = self.footer_top() + over as i32;
        Rect::new(x, top, width, self.dock_height())
    }
    /// The dock's two groups: what you say and hear, then what you show.
    fn dock_groups(&self, v: &Controller) -> [Vec<Call>; 2] {
        let mut show = vec![Call::Camera, Call::Screen];
        let private = v.direct().is_some() || matches!(v.lost(), Some(Seat::Direct { .. }));
        if !private && self.live.is_some() {
            show.push(Call::Board);
        }
        [vec![Call::Mic, Call::Menu(Menu::Mic), Call::Sound], show]
    }
    /// The dock's controls with the pill each group sits in. Hang up ends
    /// the status line; the groups share the line below, or with finger-sized
    /// targets take a line each.
    pub(super) fn dock_layout(&self) -> (Vec<(Call, Rect)>, Vec<Rect>) {
        let (mut list, mut pills) = (vec![], vec![]);
        let Some(v) = self.kept_call() else {
            return (list, pills);
        };
        let mut d = self.dock_rect();
        if d.height == 0 {
            return (list, pills);
        }
        let notice = self.problem_height_at(self.social.open);
        d.y += notice as i32;
        d.height = d.height.saturating_sub(notice);
        let coarse = self.shell.coarse;
        let side: i32 = if coarse { 44 } else { 32 };
        let (x, end) = (d.x + 12, d.x + self.dock_inside(d) as i32 - 12);
        let y = d.y + 11;
        // The line reaches 6 px past its faces and stops 8 px short of the
        // hang-up button.
        let line = (end - side - 8 - (x - 6)).max(0) as u32;
        list.push((Call::Status, Rect::new(x - 6, y, line, side as u32)));
        let hang = Rect::new(end - side, y, side as u32, side as u32);
        list.push((Call::Hang, hang));
        if self.stage_shown() {
            return (list, pills);
        }
        let y = y + side + 10;
        for (row, group) in self.dock_groups(v).into_iter().enumerate() {
            let caret = |c: &Call| matches!(c, Call::Menu(_));
            // For a mouse the caret is narrow and laps 4 px over its button.
            // A finger's group takes the whole line, which its buttons share.
            let carets = group.iter().filter(|c| caret(c)).count() as i32;
            let plain = group.len() as i32 - carets;
            let wide = if coarse {
                end - x
            } else {
                34 * plain + 12 * carets + 6
            };
            let left = if coarse || row == 0 { x } else { end - wide };
            let (top, tall) = if coarse {
                (y + 58 * row as i32, 50)
            } else {
                (y, 34)
            };
            pills.push(Rect::new(left, top, wide.max(0) as u32, tall));
            let mut at = left + 3;
            let (mut room, mut rest) = (wide - 6 - 44 * carets, plain);
            for c in group {
                let (from, w) = match (caret(&c), coarse) {
                    (true, true) => (at, 44),
                    (true, false) => (at - 4, 16),
                    (false, false) => (at, 34),
                    (false, true) => {
                        let w = (room / rest).max(0);
                        (room, rest) = (room - w, rest - 1);
                        (at, w)
                    }
                };
                let (inset, h) = if coarse { (3, 44) } else { (2, 30) };
                list.push((c, Rect::new(from, top + inset, w as u32, h)));
                at = from + w;
            }
        }
        (list, pills)
    }
    /// The dock's width inside the rail's edge, which has a line beside the
    /// room and none as a drawer.
    fn dock_inside(&self, d: Rect) -> u32 {
        d.width.saturating_sub(u32::from(self.geometry.w >= 768))
    }
    pub(crate) fn dock_controls(&self, list: &mut Vec<(Control, Rect)>) {
        let d = self.dock_rect();
        if d.height > 0
            && let Some(n) = self.dock_problem(d.y)
        {
            list.extend(
                n.buttons
                    .iter()
                    .map(|(f, r, _)| (Control::Call(Call::Fix(*f)), *r)),
            );
        }
        let mut dock = self.dock_layout().0;
        if !self.line_leads() {
            dock.retain(|(c, _)| *c != Call::Status);
            dock.extend(self.clock_rect().map(|r| (Call::Clock, r)));
        }
        // Where a caret laps over its button the pointer is on the caret.
        for i in 1..dock.len() {
            let (next, r) = (dock[i].1, &mut dock[i - 1].1);
            if next.y == r.y && next.x < r.x + r.width as i32 {
                r.width = (next.x - r.x).max(0) as u32;
            }
        }
        list.extend(dock.into_iter().map(|(c, r)| (Control::Call(c), r)));
    }
    /// Pressing a control of the dock or the bar.
    pub(crate) fn call_action(&mut self, c: Call) {
        if let Call::Fix(fix) = c {
            return self.problem_action(fix);
        }
        if !matches!(c, Call::Pick(_) | Call::Pop) {
            let board = self.board_open();
            let open = self.shut_pop();
            match c {
                // Its own button puts the soundboard away, and so does
                // More's while it stands in More.
                Call::Board | Call::Menu(Menu::More) if board => return,
                Call::Menu(m) if open != Some(m) => {
                    let popout = self.in_popout();
                    return self.shell.pop.open(m, popout);
                }
                Call::Menu(_) => return,
                Call::Footer | Call::More(_) => return self.menu_action(c),
                Call::Invite => return self.invite_from_call(),
                _ => {}
            }
        }
        // The bar stays under a call that failed, and leaves its room.
        if c == Call::Hang {
            return self.leave_voice();
        }
        if c == Call::Status {
            if self.line_leads() {
                self.open_call_view()
            }
            return;
        }
        let Some(v) = self.voice.as_mut() else { return };
        if let Call::Pick(id) = c {
            let (index, value) = super::menus::pick(id);
            return v.choose(index, value);
        }
        if v.current.is_none() && c != Call::Board {
            return;
        }
        match c {
            Call::Pick(_)
            | Call::Menu(_)
            | Call::More(_)
            | Call::Footer
            | Call::Pop
            | Call::Fix(_)
            | Call::Hang
            | Call::Status
            | Call::Clock
            | Call::Invite => {}
            Call::Mic => v.press_microphone(),
            Call::Sound => v.deafen(),
            Call::Camera => v.toggle_camera(),
            Call::Screen if v.sharing() => v.stop(Source::Screen),
            // Only over the stage there; a panel in front waits.
            Call::Screen if self.parked() => {
                self.in_stage_window(|chat| {
                    if chat.stage_panel() {
                        chat.call_action(c)
                    }
                });
            }
            Call::Screen => {
                // The question is on the stage, so no drawer stays over it.
                self.close_drawers();
                self.dm_close_drawer();
                self.open_call_view();
                self.media_action(Share);
            }
            Call::Board => self.open_board(),
        }
    }
    /// Advances the call's clock; true when it is on screen and its second
    /// turned over.
    pub(crate) fn call_tick(&mut self, now: u64) -> bool {
        let told = self.trouble_tick(now);
        let live = self
            .voice
            .as_ref()
            .is_some_and(|v| v.connected && v.current.is_some());
        let c = &mut self.shell.clock;
        if !live {
            *c = Clock::default();
            return told;
        }
        let since = *c.since.get_or_insert(now);
        let seconds = now.saturating_sub(since) / 1000;
        c.next = Some(since + (seconds + 1) * 1000);
        told | (std::mem::replace(&mut c.seconds, seconds) != seconds
            && self.clock_rect().is_some())
    }
    /// A moderator moved the call to another room, whose time and view start
    /// afresh, as on the web (voiceHolder.ts, RoomContainer.tsx `CallStage`).
    pub(crate) fn call_moved(&mut self) {
        self.shell.clock = Clock::default();
        self.shell.stage.since = None;
        self.shell.stage.scroll = 0;
        self.voice_press = None;
        if !self.shell.share_warning {
            self.shell.media_focus = None;
        }
        // The bar's own panel goes with it, and the dock's stays.
        if self.stage_shown() || self.shell.pop.popout {
            self.shell.pop.menu = None;
        }
    }
    pub(crate) fn call_frame(&self) -> Option<u64> {
        let next = self.shell.clock.next.into_iter();
        next.chain(self.shell.told.due()).min()
    }
    fn call_button(&self, s: &mut Surface, v: &Controller, c: Call, b: Rect) {
        let control = Control::Call(c);
        let (glyph, pressed, muted) = match c {
            Call::Mic => (
                if v.silent() { "micSlash" } else { "mic" },
                false,
                v.silent(),
            ),
            Call::Sound => (
                if v.deaf {
                    "headphonesSlash"
                } else {
                    "headphones"
                },
                false,
                v.deaf,
            ),
            Call::Camera => ("camera", v.camera(), false),
            Call::Screen => ("screencast", v.sharing(), false),
            Call::Menu(_) => ("caret", false, false),
            _ => ("board", false, false),
        };
        let size = if matches!(c, Call::Menu(_)) { 12 } else { 16 };
        // An open panel keeps the button it hangs from lit.
        let open = match c {
            Call::Menu(m) => self.pop_here() == Some(m),
            Call::Board => self.board_open(),
            _ => false,
        };
        let hot = open || self.shell_hover() == Some(control);
        let (bg, fg) = if muted {
            (self.appearance.tones.danger_soft, RED)
        } else if pressed {
            (BRAND, ON_BRAND)
        } else if hot {
            (OVER, INK)
        } else if matches!(c, Call::Menu(_)) {
            (Color::default(), DIM)
        } else {
            (Color::default(), BODY)
        };
        // What a call that failed leaves nothing to do steps back.
        let answers = v.current.is_some() || matches!(c, Call::Menu(_) | Call::Board);
        let fg = if answers { fg } else { DIM };
        let bg = s.ease("dock fill", c, bg, FAST);
        let fg = s.ease("dock ink", c, fg, FAST);
        if bg.a > 0 {
            s.rounded(b, 9, bg);
        }
        let at = Rect::new(
            b.x + (b.width as i32 - size as i32) / 2,
            b.y + (b.height as i32 - size as i32) / 2,
            size,
            size,
        );
        // The caret turns over while its panel is open.
        let turn = if matches!(c, Call::Menu(_)) {
            let to = if open { 180. } else { 0. };
            s.ease("dock caret", c, to, BASE.calm(Calm::None))
        } else {
            0.
        };
        s.group(Pose::REST.turned(turn), at, |s| {
            icon(s, glyph, at.x, at.y, size, fg)
        });
        self.rail_focus_in(s, control, b, 9);
    }
    /// The faces of the others in the call, three at most, speakers first.
    fn paint_faces(&self, s: &mut Surface, v: &Controller, x: i32, y: i32) -> i32 {
        let mut others = others(v, &self.shell.me_id);
        if others.is_empty() {
            return x;
        }
        others.sort_by_key(|(_, heard)| !heard);
        // The web's faces are positioned, so they lie over every ring and
        // over the end of "+N".
        let mut cx = x;
        for (_, heard) in others.iter().take(3) {
            if *heard {
                // `0 0 0 3.5px var(--accent)`, under the ground's 2 px: a
                // ring of a pixel and a half.
                let ring = Rect::new(cx - 4, y - 4, 30, 30);
                s.group(Pose::REST.scaled(29. / 30.), ring, |s| {
                    s.rounded(ring, 15, BRAND)
                });
            }
            s.rounded(Rect::new(cx - 2, y - 2, 26, 26), 13, PANEL);
            cx += 16;
        }
        if others.len() > 3 {
            // `.ds-more`: 10 px at 650 with tabular figures.
            let face = Face::new(10, 650).tabular();
            let more = format!("+{}", others.len() - 3);
            let tw = face.width(&more);
            let w = (tw + 10).max(22);
            s.rounded(Rect::new(cx - 2, y - 2, w + 4, 26), 13, PANEL);
            let ground = self.appearance.tones.surface_active;
            s.rounded(Rect::new(cx, y, w, 22), 11, ground);
            let from = cx + (w - tw) as i32 / 2;
            let line = LineBox::centred(10, y, 22);
            crate::view::label_face(s, from, line, cx + w as i32, &more, face, INK);
            cx += w as i32 - 6;
        }
        for (i, (id, _)) in others.iter().take(3).enumerate() {
            crate::view::avatar(self, s, x + 16 * i as i32, y, 22, id, None);
        }
        cx + 14
    }
    /// Whether the status line is the way back to the call: your screen is
    /// out or the call's activity goes on, out of view. Otherwise it is plain
    /// words, as on the web.
    pub(super) fn line_leads(&self) -> bool {
        let sharing = self.live_call().is_some_and(screen_out);
        sharing && !self.stage_shown() || self.activity_away().is_some()
    }
    /// The status line's words while the call's activity runs on out of view.
    pub(super) fn away_words(&self) -> Option<String> {
        self.activity_away().map(|name| {
            tr_fmt!(
                "{} w tle",
                "{} in the background",
                "{} im Hintergrund",
                name
            )
        })
    }
    /// Where the status line leads.
    fn line_title(&self) -> String {
        match self.activity_away() {
            Some(name) => tr_fmt!("Wróć do {}", "Back to {}", "Zurück zu {}", name),
            None => web!("shell.returnToChannel").into(),
        }
    }
    /// What a reader hears after the status line: how the link is and where
    /// it leads.
    pub(crate) fn line_about(&self, v: &Controller) -> String {
        let back = self.line_title();
        link_words(v).map_or(back.clone(), |link| format!("{link} {back}"))
    }
    /// Where the clock stands in the status line, unless words are there.
    fn clock_rect(&self) -> Option<Rect> {
        let v = self.live_call()?;
        if headline(v).is_some() || self.activity_away().is_some() {
            return None;
        }
        let (list, _) = self.dock_layout();
        let (_, r) = list.into_iter().find(|(c, _)| *c == Call::Status)?;
        let w = CLOCK.width(&clock(self.shell.clock.seconds));
        let x = r.x + r.width as i32 - w as i32;
        Some(Rect::new(x, r.y + (r.height as i32 - 18) / 2, w, 18))
    }
    /// What the dock says of the part the pointer is on, and where that is:
    /// what a button does, how the link is on the clock, and where the
    /// status line leads once it is a way back. Nothing while a button is
    /// held or an open panel stands where the words would.
    pub(crate) fn dock_note(&self) -> Option<(Rect, String)> {
        if self.pop_here().is_some() || self.focus.pressed.is_some() {
            return None;
        }
        let (Control::Call(c), v) = (self.shell_hover()?, self.kept_call()?) else {
            return None;
        };
        let (x, y) = self.pointer?;
        let words = match c {
            Call::Clock => link_words(v)?,
            Call::Status => self.line_title(),
            _ => c.title(v)?,
        };
        let at = if c == Call::Clock {
            self.clock_rect()?
        } else {
            let (list, _) = self.dock_layout();
            list.into_iter().find(|b| b.0 == c)?.1
        };
        at.contains(x, y).then_some((at, words))
    }
    /// The dock's words on what the pointer rests on, over everything.
    pub(crate) fn paint_dock_note(&self, s: &mut Surface) {
        if let Some((at, words)) = self.dock_note() {
            self.title_note(s, ("dock", at.x, at.width), at, &words)
        }
    }
    /// The status line: faces, the channel, the clock or what is wrong.
    fn paint_status(&self, s: &mut Surface, v: &Controller, r: Rect) {
        let control = Control::Call(Call::Status);
        let status = headline(v);
        // The call's activity running on out of view makes the line a way
        // back to it, as your screen does.
        let live = self.line_leads();
        let tones = &self.appearance.tones;
        // `.ds-link` has a ground while it is the way back.
        let fill = match (live, self.shell_hover() == Some(control)) {
            (true, true) => OVER,
            (true, false) => tones.surface_hover,
            (false, _) => Color::default(),
        };
        let fill = s.ease("dock link", live, fill, FAST);
        // A finger's line is taller than its ground.
        let ground = Rect::new(r.x, r.y + (r.height as i32 - 32) / 2, r.width, 32);
        if fill.a > 0 {
            s.rounded(ground, 10, fill);
        }
        if live {
            self.rail_focus_in(s, control, ground, 10);
        }
        let mid = r.y + r.height as i32 / 2;
        let end = r.x + r.width as i32 - if live { 28 } else { 0 };
        // While the call is not up, the faces step back with it.
        let up = status.is_none_or(|(_, t)| t == Tone::Acc);
        let faces = Rect::new(r.x + 2, mid - 15, r.width, 30);
        let x = s.group(Pose::faded(if up { 1. } else { 0.45 }), faces, |s| {
            self.paint_faces(s, v, r.x + 6, mid - 11)
        });
        let (words, color) = match status {
            Some((w, t)) => (
                w.to_string(),
                match t {
                    Tone::Busy => BODY,
                    Tone::Warn => tones.warn_text,
                    Tone::Bad => RED,
                    Tone::Acc => LILAC,
                },
            ),
            None => match self.away_words() {
                Some(words) => (words, LILAC),
                None => (clock(self.shell.clock.seconds), DIM),
            },
        };
        // `.ds-time` is 12 px with tabular figures, 550 in the accent tone;
        // `.ds-name` is 13.5 px at 600.
        let time = if color == LILAC {
            Face::new(12, 550).tabular()
        } else {
            CLOCK
        };
        let title = Face::new(13, 600).and_a_half();
        let tw = time.width(&words) as i32;
        let name = ellipsize_face(&call_name(v), title, (end - tw - 8 - x).max(0) as u32);
        let y = title.line(r.y, r.height);
        crate::view::label_face(s, x, y, end - tw - 8, &name, title, INK);
        let y = LineBox::centred(12, r.y, r.height);
        crate::view::label_face(s, end - tw, y, end, &words, time, color);
        if live {
            icon(s, "arrowRight", end + 8, mid - 7, 14, LILAC);
        }
    }
    pub(crate) fn paint_dock(&self, s: &mut Surface) {
        let d = self.dock_rect();
        if d.height == 0 {
            return;
        }
        let tones = &self.appearance.tones;
        let top = Rect::new(d.x, d.y, self.dock_inside(d), 1);
        let notice = self.dock_problem(d.y);
        if let Some(n) = &notice
            && let Some(p) = self.voice.as_ref().and_then(|v| v.problem.as_ref())
        {
            s.border_start(top, tones.line_subtle);
            self.paint_problem(s, p, n, self.shell_hover(), self.shell_focus());
        }
        let Some(v) = self.kept_call() else { return };
        // It comes in with the call and with a rail that takes its place. A
        // drawer brings its own along.
        let pose = if self.geometry.w >= 768 {
            s.play("dock", self.social.open, &DOCK_IN)
        } else {
            Pose::REST
        };
        s.group(pose, d, |s| {
            if notice.is_none() {
                s.border_start(top, tones.line_subtle);
            }
            let (list, pills) = self.dock_layout();
            for pill in pills {
                s.rounded(pill, 12, tones.surface_pop);
                s.border(pill, 12, 1, LINE);
            }
            for (c, b) in list {
                match c {
                    Call::Status => self.paint_status(s, v, b),
                    Call::Hang => self.paint_hang(s, b),
                    _ => self.call_button(s, v, c, b),
                }
            }
        });
    }
    /// The one button that ends something: the bar's red face on a darker
    /// edge, onto which it sinks while it is held.
    fn paint_hang(&self, s: &mut Surface, b: Rect) {
        let control = Control::Call(Call::Hang);
        let tones = &self.appearance.tones;
        let hot = self.shell_hover() == Some(control);
        let held = self.shell_held() == Some(control);
        let sunk = s.ease("dock hang", (), if held { 2f32 } else { 0. }, SINK);
        let fill = if hot { tones.hang_hover } else { tones.hang };
        let fill = s.ease("dock hang fill", (), fill, FAST);
        s.rounded(
            Rect::new(b.x, b.y + 2, b.width, b.height),
            10,
            tones.hang_edge,
        );
        s.group(Pose::REST.moved(0., sunk), b, |s| {
            s.rounded(b, 10, fill);
            let inset = (b.width as i32 - 16) / 2;
            icon(s, "phoneX", b.x + inset, b.y + inset, 16, tones.on_hang);
            self.rail_focus_in(s, control, b, 10);
        });
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use stellarr_client::voice::{Update, fixture, keys::TALK};
    /// In a call, with the room back at its channel.
    pub(crate) fn call(w: u32, h: u32) -> ChatScene {
        let mut scene = ChatScene::new(w, h, 12);
        scene.voice = Some(fixture());
        scene.activate(Voice(0));
        scene.voice_update(Update::Connected(1));
        scene.leave_call_view();
        scene
    }
    fn listed(scene: &ChatScene, c: Call) -> bool {
        let c = Control::Call(c);
        scene.controls().iter().any(|(o, _)| *o == c)
    }
    fn press(scene: &mut ChatScene, c: Call) {
        let r = scene
            .controls()
            .into_iter()
            .find(|(o, _)| *o == Control::Call(c))
            .unwrap_or_else(|| panic!("missing {c:?}"))
            .1;
        for event in [Event::Move(r.x + 3, r.y + 3), Event::Down, Event::Up] {
            scene.event(event, 0);
        }
    }
    /// Its controls go as soon as the drawer is shut, its picture slides
    /// out with the rail, and nothing of the rail moves to take its place.
    #[test]
    fn the_dock_leaves_with_the_drawer() {
        let mut c = call(680, 800);
        c.activate(Menu);
        let (pills, rail) = (c.dock_layout().1, c.geometry.rail);
        assert!(!pills.is_empty());
        let mut s = Surface::recorder(680, 800);
        let mut shown = |c: &ChatScene, now| {
            s.frame(now, stellarr_ui::motion::Reduce::Off);
            s.reset();
            c.draw(&mut s);
            let drawn = |p| s.commands().iter().any(|k| k.rect == p);
            pills.iter().all(|p| drawn(*p))
        };
        shown(&c, 1000);
        assert!(shown(&c, 2000));
        c.shell.drawer = false;
        c.relayout();
        assert_eq!((c.dock_height(), c.geometry.rail), (0, rail));
        assert!(shown(&c, 3000) && shown(&c, 3010));
        assert!(!shown(&c, 3200));
    }
    #[test]
    fn voice_dock_sits_above_the_account_row_or_in_the_drawer() {
        for w in [1280, 680, 320] {
            let mut scene = call(w, 800);
            let g = &scene.geometry;
            // The conversation keeps its full height at every width.
            assert_eq!(g.viewport.y, TOP);
            if w >= 768 {
                let d = scene.dock_rect();
                assert_eq!(d.y + d.height as i32, 800 - 78);
                assert_eq!(g.rail.y + g.rail.height as i32, d.y);
            } else {
                assert_eq!(scene.dock_height(), 0);
                assert!(
                    !scene
                        .controls()
                        .iter()
                        .any(|(c, _)| matches!(c, Control::Call(_)))
                );
                scene.activate(Menu);
                assert_eq!(scene.dock_height(), DOCK);
            }
            let list = scene.controls();
            for (c, r) in &list {
                if matches!(c, Control::Call(_)) {
                    assert!(r.x >= 0 && r.x as u32 + r.width <= w, "{c:?} {r:?}");
                    for (o, q) in &list {
                        if matches!(o, Control::Call(_)) && o != c {
                            assert!(r.intersection(*q).is_none(), "{c:?} {o:?}");
                        }
                    }
                }
            }
            scene.leave_voice();
            assert_eq!(scene.dock_height(), 0);
            assert!(
                !scene
                    .controls()
                    .iter()
                    .any(|(c, _)| matches!(c, Control::Call(_)))
            );
        }
    }
    #[test]
    fn voice_dock_controls_toggle_and_keep_capture_consent() {
        let mut scene = call(1280, 800);
        for muted in [true, false] {
            press(&mut scene, Call::Mic);
            assert_eq!(scene.voice.as_ref().unwrap().muted, muted);
        }
        press(&mut scene, Call::Sound);
        let v = scene.voice.as_ref().unwrap();
        // What you hear is off; what you say goes on until you mute it.
        assert!(v.deaf && !v.muted);
        press(&mut scene, Call::Mic);
        assert!(scene.voice.as_ref().unwrap().muted);
        press(&mut scene, Call::Sound);
        // The camera is on for everybody at once and opens nothing here.
        let shown = scene.stage_panel();
        for on in [true, false] {
            press(&mut scene, Call::Camera);
            assert_eq!(scene.voice.as_ref().unwrap().camera(), on);
            assert_eq!(scene.stage_panel(), shown);
        }
        press(&mut scene, Call::Screen);
        assert!(scene.shell.share_warning);
        assert!(scene.voice.as_ref().unwrap().source().is_none());
        scene.media_action(ConfirmShare);
        scene.leave_call_view();
        assert!(scene.voice.as_ref().unwrap().sharing());
        assert_eq!(
            headline(scene.voice.as_ref().unwrap()),
            Some((web!("shell.voiceScreen"), Tone::Acc))
        );
        press(&mut scene, Call::Status);
        assert!(scene.stage_panel());
        scene.leave_call_view();
        press(&mut scene, Call::Screen);
        assert!(!scene.voice.as_ref().unwrap().sharing());
        scene.open_call_view();
        // The dock stands beside the call's room and ends the call there too.
        press(&mut scene, Call::Hang);
        assert!(scene.voice.as_ref().unwrap().current.is_none());
        assert!(!scene.stage_shown());
    }
    #[test]
    fn voice_phone_window_reaches_mute_sound_and_hang_up_in_the_drawer() {
        let mut scene = call(320, 700);
        scene.activate(Menu);
        press(&mut scene, Call::Mic);
        assert!(scene.voice.as_ref().unwrap().muted);
        press(&mut scene, Call::Sound);
        assert!(scene.voice.as_ref().unwrap().deaf);
        press(&mut scene, Call::Sound);
        scene.voice.as_mut().unwrap().capture(Some(Source::Screen));
        press(&mut scene, Call::Screen);
        assert!(scene.voice.as_ref().unwrap().source().is_none());
        scene.voice.as_mut().unwrap().capture(Some(Source::Screen));
        press(&mut scene, Call::Status);
        assert!(scene.stage_panel());
        scene.event(Event::Key(Key::Escape), 0);
        scene.activate(Menu);
        press(&mut scene, Call::Hang);
        assert!(scene.voice.as_ref().unwrap().current.is_none());
    }
    #[test]
    fn voice_status_name_ellipsizes_within_its_space() {
        for n in 0..160 {
            let text = ellipsize("Przy ognisku i gwiazdach", 13, n);
            assert!(width(&text, 13) <= n);
            assert!(text.is_empty() || text.ends_with('…') || text == "Przy ognisku i gwiazdach");
        }
        let title = "Postawiłem drugą instancję testową za Cloudflare";
        assert_eq!(
            ellipsize_face(title, Face::new(12, 550), 165),
            "Postawiłem drugą instancję …"
        );
    }
    #[test]
    fn voice_clock_turns_over_each_second_and_resets_on_leave() {
        let mut scene = call(1280, 800);
        assert!(!scene.call_tick(500));
        assert_eq!(scene.call_frame(), Some(1500));
        assert!(!scene.call_tick(1400));
        assert!(scene.call_tick(1500));
        assert_eq!(clock(scene.shell.clock.seconds), "00:01");
        assert!(scene.call_tick(62_600));
        assert_eq!(clock(scene.shell.clock.seconds), "01:02");
        scene.leave_voice();
        assert!(!scene.call_tick(63_000));
        assert_eq!(scene.call_frame(), None);
        assert_eq!(clock(scene.shell.clock.seconds), "00:00");
    }
    /// A moderator moves the call: the dock and the open stage are the other
    /// room's, connecting, with a clock of their own, and the stage's window
    /// stays. Cinema was the last room's.
    #[test]
    fn a_moved_call_is_the_other_rooms_with_a_new_clock() {
        for out in [false, true] {
            let mut scene = call(1280, 800);
            scene.open_call_view();
            scene.media_action(Cinema);
            if out {
                scene.media_action(PopOut);
            }
            scene.call_tick(500);
            assert!(scene.shell.clock.since.is_some());
            let (first, second) = {
                let v = scene.voice.as_ref().unwrap();
                (call_name(v), v.rooms[1].clone())
            };
            // An older call's word leaves everything as it was.
            scene.voice_update(Update::Moved(0, second.id.clone()));
            assert!(scene.cinema() && call_name(scene.voice.as_ref().unwrap()) == first);
            scene.voice_update(Update::Moved(1, second.id.clone()));
            let v = scene.voice.as_ref().unwrap();
            assert_eq!(call_name(v), second.name);
            assert_eq!(
                headline(v),
                Some((web!("shell.voiceConnecting"), Tone::Busy))
            );
            assert!(scene.shell.clock.since.is_none() && !scene.cinema());
            scene.windows();
            assert_eq!((scene.popped(), scene.stage_shown()), (out, !out));
            scene.voice_update(Update::Connected(1));
            assert!(headline(scene.voice.as_ref().unwrap()).is_none());
            scene.call_tick(90_000);
            assert_eq!(clock(scene.shell.clock.seconds), "00:00");
        }
    }
    const LOST: &str = "Połączenie głosowe zostało zakończone.";
    /// The web keeps the seat of a call that failed: its line says so, the
    /// channel's row joins again, and the call's room says why.
    #[test]
    fn a_failed_call_keeps_its_dock_and_its_room_says_why() {
        use super::super::problem::Fix;
        let mut scene = call(1280, 800);
        let (before, rail) = (scene.dock_layout(), scene.geometry.rail.height);
        let name = call_name(scene.live_call().unwrap());
        scene.voice_update(Update::Failed(1, LOST));
        assert!(scene.live_call().is_none());
        assert_eq!(scene.dock_layout(), before, "nothing moves");
        let v = scene.voice.as_ref().unwrap();
        assert_eq!(headline(v), Some((web!("shell.voiceFailed"), Tone::Bad)));
        assert_eq!(call_name(v), name);
        assert!(scene.live.as_ref().is_none_or(|l| l.notice.is_empty()));
        // Without a call its buttons change nothing. The panels' choices are
        // for the next one too.
        press(&mut scene, Call::Mic);
        assert!(!scene.voice.as_ref().unwrap().muted);
        press(&mut scene, Call::Menu(Menu::Mic));
        scene.event(Event::Tab { reverse: false }, 0);
        let was = scene.voice.as_ref().unwrap().choice(3);
        scene.event(Event::Key(Key::Down), 0);
        assert_ne!(scene.voice.as_ref().unwrap().choice(3), was);
        scene.event(Event::Key(Key::Escape), 0);
        assert!(!listed(&scene, Call::Status));
        scene.activate(Voice(0));
        assert!(scene.stage_panel() && scene.live_call().is_some());
        // Failing there, it stays in the room that says why.
        scene.voice_update(Update::Failed(3, LOST));
        assert!(scene.live_call().is_none() && scene.stage_panel());
        assert_eq!(scene.dock_height(), LINE_ONLY);
        scene.call_action(Call::Fix(Fix::Reconnect));
        let v = scene.voice.as_ref().unwrap();
        assert!(v.current.is_some() && v.problem.is_none());
        assert_eq!(scene.dock_height(), LINE_ONLY);
        // Hanging up leaves a call that failed as well.
        scene.leave_call_view();
        scene.voice_update(Update::Failed(5, LOST));
        assert_eq!(scene.dock_height(), DOCK);
        press(&mut scene, Call::Hang);
        assert_eq!(scene.dock_height(), 0);
        assert_eq!(scene.geometry.rail.height, rail + DOCK);
        // Without the rail on screen the toast still says it.
        let mut scene = call(680, 800);
        scene.voice_update(Update::Failed(1, LOST));
        assert_eq!(scene.dock_height(), 0);
    }
    /// In a narrow window neither the dock nor the room may be on screen, and
    /// a call goes on without a microphone.
    #[test]
    fn nobody_hearing_you_is_said_without_the_dock_too() {
        use stellarr_client::voice::{DeviceKind, Fallback};
        let mic = |change| Update::Device(1, DeviceKind::Microphone, change);
        for w in [680, 1280] {
            let mut scene = signed_in(w);
            let said = |s: &ChatScene| !s.live.as_ref().unwrap().notice.is_empty();
            scene.voice_update(mic(Fallback::Denied));
            assert_eq!(said(&scene), w == 680);
            assert_eq!(scene.dock_height() > 0, w == 1280);
            scene.voice_update(mic(Fallback::Back));
            assert!(!said(&scene));
            // Another word there is not its to take away.
            scene.voice_update(mic(Fallback::Unavailable));
            scene.notice("x");
            scene.voice_update(mic(Fallback::Back));
            assert!(said(&scene));
        }
    }
    fn signed_in(w: u32) -> ChatScene {
        let names = vec!["Ognisko".into()];
        let mut scene = ChatScene::connected(w, 800, "S".into(), "QA".into(), names);
        let mut v = fixture();
        v.select(Some(0));
        v.update(Update::Connected(1));
        scene.voice = Some(v);
        scene.resize(w, 800);
        scene
    }
    /// The server ended it, so there is no seat to go back to: the notice
    /// alone says why, for a while.
    #[test]
    fn a_call_the_server_ended_leaves_only_its_notice() {
        use super::super::problem::title;
        use stellarr_client::voice::problem::Kind;
        const KICKED: &str = "Moderator rozłączył Cię z kanału głosowego.";
        let mut scene = call(1280, 800);
        scene.voice_update(Update::Failed(1, KICKED));
        assert!(scene.kept_call().is_none() && scene.dock_layout().0.is_empty());
        assert!(scene.dock_height() > 0);
        assert!(
            scene
                .call_trouble()
                .is_some_and(|t| t.starts_with(title(Kind::Kicked)))
        );
        let rail = scene.geometry.rail.height;
        assert!(!scene.call_tick(1_000) && scene.dock_height() > 0);
        assert_eq!(scene.call_frame(), Some(13_000));
        assert!(!scene.call_tick(12_999) && scene.call_tick(13_000));
        assert_eq!((scene.dock_height(), scene.call_frame()), (0, None));
        assert!(scene.geometry.rail.height > rail);
    }
    /// The dock's own word on what went wrong has no cross, as no notice of
    /// the web's has. What is over goes by itself, what lasts stays.
    #[test]
    fn the_docks_notice_of_what_is_over_goes_by_itself() {
        use super::super::problem::Fix;
        let mut scene = call(1280, 800);
        let told = |s: &ChatScene| s.dock_problem(0).is_some();
        let fail = |s: &mut ChatScene| {
            press(s, Call::Camera);
            // Only the capture under way can fail, whichever it is by now.
            let failed = (0..99).any(|epoch| {
                s.voice_update(Update::VideoError(1, epoch, Source::Camera, "x"));
                !s.voice.as_ref().unwrap().camera()
            });
            assert!(failed);
        };
        fail(&mut scene);
        scene.call_tick(0);
        assert!(listed(&scene, Call::Fix(Fix::Retry)));
        // Under the pointer it waits.
        let card = scene.dock_problem(scene.dock_rect().y).unwrap().card;
        scene.event(Event::Move(card.x + 20, card.y + 10), 0);
        scene.call_tick(12_500);
        assert!(told(&scene));
        scene.event(Event::Move(700, 300), 0);
        scene.call_tick(14_000);
        assert!(!told(&scene));
        assert_eq!(scene.dock_height(), DOCK);
        assert!(scene.voice.as_ref().unwrap().problem.is_some());
        // The same again is told again, and trying anew takes it away.
        fail(&mut scene);
        assert!(told(&scene));
        press(&mut scene, Call::Fix(Fix::Retry));
        assert!(!told(&scene));
        scene.call_action(Call::Camera);
        // Read in the call's room, it is not told beside it.
        fail(&mut scene);
        scene.open_call_view();
        scene.call_tick(20_000);
        scene.leave_call_view();
        assert!(!told(&scene));
        // Somebody's sound that does not arrive is told for as long.
        scene.call_action(Call::Camera);
        scene.voice_update(Update::Unheard(1, true));
        scene.call_tick(21_000);
        scene.call_tick(90_000);
        assert!(told(&scene));
    }
    /// The web's dock answers from the moment you join: a screen asked for
    /// then is shown once the call is up, and the soundboard opens.
    #[test]
    fn the_screen_and_the_soundboard_answer_while_the_call_connects() {
        let mut scene = call(1280, 800);
        let v = scene.voice.as_mut().unwrap();
        v.select(None);
        v.select(Some(0));
        let g = 3;
        scene.relayout();
        assert!(!scene.voice.as_ref().unwrap().connected);
        press(&mut scene, Call::Screen);
        assert!(scene.shell.share_warning);
        scene.media_action(ConfirmShare);
        scene.leave_call_view();
        let v = scene.voice.as_ref().unwrap();
        assert!(v.sharing() && headline(v).unwrap().1 == Tone::Busy);
        scene.voice_update(Update::Connected(g));
        let v = scene.voice.as_ref().unwrap();
        assert_eq!(headline(v), Some((web!("shell.voiceScreen"), Tone::Acc)));
    }
    /// The conversation does not show a private call that failed, so the
    /// dock says why itself, with the way back to the call.
    #[test]
    fn a_failed_private_call_says_why_in_the_dock() {
        use super::super::problem::Fix;
        let mut scene = call(1280, 800);
        let v = scene.voice.as_mut().unwrap();
        v.call("dm1", "Maja Nowak", "maja", false);
        let g = 2;
        scene.voice_update(Update::Connected(g));
        scene.voice_update(Update::Failed(g, LOST));
        assert_eq!(
            call_name(scene.kept_call().unwrap()),
            "Rozmowa z Maja Nowak"
        );
        assert!(scene.dock_height() > DOCK && scene.dock_problem(0).is_some());
        assert!(!scene.dock_layout().0.iter().any(|b| b.0 == Call::Board));
        assert!(!listed(&scene, Call::Status));
        assert!(!scene.stage_shown());
        press(&mut scene, Call::Fix(Fix::Reconnect));
        assert!(scene.stage_shown());
        let v = scene.voice.as_ref().unwrap();
        assert!(v.direct() == Some("dm1") && v.problem.is_none());
    }
    /// The web's line for a private call, from the first second to a failed
    /// one: the words for it and the other side's face, which steps back
    /// while they are not there.
    #[test]
    fn a_private_calls_line_has_its_words_and_their_face_in_every_state() {
        use stellarr_client::voice::{Member, Roster};
        let mut scene = call(1280, 800);
        let v = scene.voice.as_mut().unwrap();
        v.call("dm1", "Maja Nowak", "maja", false);
        let line = |scene: &ChatScene| {
            let v = scene.kept_call().unwrap();
            assert_eq!(others(v, &scene.shell.me_id), [("maja", false)]);
            let (list, _) = scene.dock_layout();
            let r = list.iter().find(|b| b.0 == Call::Status).unwrap().1;
            let face = Rect::new(r.x + 6, r.y + r.height as i32 / 2 - 11, 22, 22);
            let mut s = Surface::recorder(1280, 800);
            scene.paint_dock(&mut s);
            assert!(s.commands().iter().any(|k| k.rect == face));
            scene.call_words().unwrap()
        };
        let named = |state: &str| format!("Rozmowa z Maja Nowak, {state}");
        assert_eq!(line(&scene), named(web!("shell.voiceConnecting")));
        scene.voice_update(Update::Connected(2));
        assert_eq!(line(&scene), named(web!("dm.calling")));
        // They are there, though your own seat is not listed yet.
        scene.voice_update(Update::Roster(Roster {
            channel_id: "dm1".into(),
            sequence: 1,
            participants: vec![Member {
                user_id: "maja".into(),
                display_name: "Maja Nowak".into(),
                ..Default::default()
            }],
        }));
        assert_eq!(line(&scene), named("Połączono"));
        scene.voice_update(Update::Speakers(2, vec!["maja".into()]));
        assert_eq!(others(scene.kept_call().unwrap(), ""), [("maja", true)]);
        scene.voice_update(Update::Failed(2, LOST));
        assert_eq!(line(&scene), named(web!("shell.voiceFailed")));
    }
    #[test]
    fn voice_status_words_follow_connection_quality_and_sharing() {
        let mut scene = call(1280, 800);
        scene.voice.as_mut().unwrap().select(Some(0));
        for (waits, words) in [
            (true, web!("shell.voiceRequestingMic")),
            (false, web!("shell.voiceConnecting")),
        ] {
            scene.voice_update(Update::Opening(2, waits));
            let said = headline(scene.voice.as_ref().unwrap());
            assert_eq!(said, Some((words, Tone::Busy)));
        }
        scene.voice_update(Update::Connected(2));
        assert_eq!(headline(scene.voice.as_ref().unwrap()), None);
        // A slow link is told on the clock; only a broken one takes its place.
        for _ in 0..4 {
            scene.voice_update(Update::Link(2, Some(420), 0.0));
        }
        assert_eq!(headline(scene.voice.as_ref().unwrap()), None);
        scene.voice_update(Update::Unsteady(2, true));
        assert_eq!(
            headline(scene.voice.as_ref().unwrap()),
            Some((web!("shell.voiceDegraded"), Tone::Warn))
        );
        scene.voice.as_mut().unwrap().capture(Some(Source::Screen));
        assert_eq!(
            headline(scene.voice.as_ref().unwrap()),
            Some((web!("shell.voiceScreen"), Tone::Acc))
        );
        // While the server is away that comes first, your screen or not, and
        // the line is no way back.
        assert!(link_words(scene.voice.as_ref().unwrap()).is_none());
        assert!(listed(&scene, Call::Status));
        scene.voice_update(Update::Reconnecting(2, true));
        assert_eq!(
            headline(scene.voice.as_ref().unwrap()),
            Some((web!("shell.voiceReconnecting"), Tone::Warn))
        );
        assert!(!listed(&scene, Call::Status));
        scene.voice.as_mut().unwrap().capture(None);
        assert!(link_words(scene.voice.as_ref().unwrap()).is_none());
        scene.voice_update(Update::Reconnecting(2, false));
        scene.voice_update(Update::Unsteady(2, false));
        assert_eq!(headline(scene.voice.as_ref().unwrap()), None);
    }
    /// The places read off the web's `.voice-dock` in a 268 px rail.
    #[test]
    fn the_dock_has_the_webs_measures() {
        let mut scene = call(1280, 800);
        let d = scene.dock_rect();
        let end = d.x + d.width as i32 - 1 - 12;
        let place = |list: &[(Call, Rect)], c| list.iter().find(|b| b.0 == c).unwrap().1;
        let (list, pills) = scene.dock_layout();
        let show = 34 * (list.len() as i32 - 5) + 6;
        assert_eq!(d.height, 97);
        assert_eq!(
            place(&list, Call::Hang),
            Rect::new(end - 32, d.y + 11, 32, 32)
        );
        assert_eq!(
            pills,
            [
                Rect::new(d.x + 12, d.y + 53, 86, 34),
                Rect::new(end - show, d.y + 53, show as u32, 34)
            ]
        );
        // The caret laps over the microphone's button and has the pointer there.
        let (mic, caret) = (place(&list, Call::Mic), place(&list, Call::Menu(Menu::Mic)));
        assert_eq!((mic.width, caret.x - mic.x, caret.width), (34, 30, 16));
        let lap = (caret.x + 1, caret.y + 15);
        for event in [Event::Move(lap.0, lap.1), Event::Down, Event::Up] {
            scene.event(event, 0);
        }
        assert_eq!(scene.shell.pop.menu, Some(Menu::Mic));
        // A finger has a line for each group.
        let mut scene = call(1280, 800);
        scene.shell.coarse = true;
        scene.relayout();
        let d = scene.dock_rect();
        let (list, pills) = scene.dock_layout();
        assert_eq!(d.height, 183);
        let tops: Vec<_> = pills.iter().map(|p| (p.y - d.y, p.height)).collect();
        assert_eq!(tops, [(65, 50), (123, 50)]);
        assert!(pills.iter().all(|p| p.width == d.width - 25));
        assert_eq!(place(&list, Call::Menu(Menu::Mic)).width, 44);
        for (c, r) in &list {
            assert!(r.width >= 44 && r.height == 44, "{c:?} {r:?}");
        }
        let last = list.last().unwrap().1;
        assert_eq!(last.x + last.width as i32, end - 3);
    }
    #[test]
    fn the_dock_says_that_the_sound_is_gone_until_the_call_is_up_again() {
        let mut scene = call(1280, 800);
        scene.voice_update(Update::MediaLost(1));
        let failed = Some((web!("shell.voiceFailed"), Tone::Bad));
        assert_eq!(headline(scene.voice.as_ref().unwrap()), failed);
        assert!(link_words(scene.voice.as_ref().unwrap()).is_none());
        // Its room says why, where the channel's row leads.
        assert_eq!(scene.dock_height(), DOCK);
        scene.activate(Voice(0));
        assert!(scene.stage_panel() && scene.dock_height() == LINE_ONLY);
        scene.leave_call_view();
        scene.voice_update(Update::Connected(1));
        assert_eq!(headline(scene.voice.as_ref().unwrap()), None);
    }
    #[test]
    fn the_dock_comes_in_once_and_its_buttons_come_to_rest() {
        use stellarr_ui::motion::Reduce;
        let mut scene = call(1280, 800);
        let mut s = Surface::recorder(1280, 800);
        let mut draw = |scene: &ChatScene, now| {
            s.frame(now, Reduce::Off);
            s.group(Pose::REST, Rect::new(0, 0, 1280, 800), |s| {
                scene.paint_dock(s)
            });
            s.next_frame()
        };
        assert!(draw(&scene, 1000).is_some());
        assert!(draw(&scene, 1100).is_some());
        assert_eq!(draw(&scene, 1300), None);
        // Held, the button that hangs up sinks, and it comes back up.
        let list = scene.dock_layout().0;
        let r = list.iter().find(|b| b.0 == Call::Hang).unwrap().1;
        scene.event(Event::Move(r.x + 5, r.y + 5), 0);
        scene.event(Event::Down, 0);
        assert_eq!(scene.shell_held(), Some(Control::Call(Call::Hang)));
        assert!(draw(&scene, 2000).is_some());
        assert_eq!(draw(&scene, 2200), None);
        scene.event(Event::Leave, 0);
        assert_eq!(scene.shell_held(), None);
        assert!(draw(&scene, 3000).is_some());
        assert_eq!(draw(&scene, 3200), None);
        // The caret turns with its panel.
        scene.shell.pop.open(Menu::Mic, false);
        assert!(draw(&scene, 4000).is_some());
        assert_eq!(draw(&scene, 4200), None);
    }
    #[test]
    fn a_resting_pointer_learns_what_the_docks_buttons_do() {
        let mut scene = call(1280, 800);
        let note = |scene: &mut ChatScene, c: Call| {
            let list = scene.dock_layout().0;
            let r = list.into_iter().find(|b| b.0 == c).unwrap().1;
            scene.event(Event::Move(r.x + 3, r.y + 3), 0);
            scene.dock_note().map(|n| n.1)
        };
        let says = |words: &str| Some(words.to_owned());
        assert_eq!(note(&mut scene, Call::Mic), says("Wycisz"));
        // Pressed it is quiet, until it does the other thing and says so.
        scene.event(Event::Down, 0);
        assert!(scene.title_hushed("Wycisz"));
        scene.event(Event::Up, 0);
        assert_eq!(scene.dock_note().map(|n| n.1), says("Wyłącz wyciszenie"));
        assert!(!scene.title_hushed("Wyłącz wyciszenie"));
        press(&mut scene, Call::Mic);
        assert_eq!(note(&mut scene, Call::Camera), says("Włącz kamerę"));
        press(&mut scene, Call::Camera);
        assert_eq!(note(&mut scene, Call::Camera), says("Wyłącz kamerę"));
        scene.voice.as_mut().unwrap().fixture_camera_opens();
        assert_eq!(note(&mut scene, Call::Camera), says("Włączam kamerę"));
        scene.voice.as_mut().unwrap().capture(None);
        assert_eq!(note(&mut scene, Call::Sound), says("Wycisz dźwięk"));
        press(&mut scene, Call::Sound);
        assert_eq!(note(&mut scene, Call::Sound), says("Włącz dźwięk"));
        assert_eq!(note(&mut scene, Call::Hang), says("Rozłącz"));
        // The line says where it leads only once it is a way back.
        assert_eq!(note(&mut scene, Call::Status), None);
        scene.voice.as_mut().unwrap().capture(Some(Source::Screen));
        assert_eq!(note(&mut scene, Call::Status), says("Wróć do kanału"));
        assert_eq!(
            note(&mut scene, Call::Screen),
            says("Zakończ udostępnianie")
        );
        // Push to talk adds the key that opens the microphone, if any does.
        scene.voice.as_mut().unwrap().toggle_talk_mode();
        let words = note(&mut scene, Call::Mic).unwrap();
        assert!(words.contains("Brak klawisza mówienia"), "{words}");
        let v = scene.voice.as_mut().unwrap();
        let key = v.keys.0[0].take();
        v.keys.assign(TALK, key).unwrap();
        let held = format!("przytrzymaj {}", talk_key(v));
        let words = note(&mut scene, Call::Mic).unwrap();
        assert!(words.ends_with(&held), "{words}");
    }
    #[test]
    fn voice_clock_tells_the_links_quality_and_round_trip() {
        let mut scene = call(1280, 800);
        let read = |scene: &ChatScene| {
            let hang = Control::Call(Call::Hang);
            let at = scene.controls().into_iter().find(|(c, _)| *c == hang);
            let (_, line) = scene.dock_words(hang, at?.1)?;
            line.description().map(str::to_owned)
        };
        let measuring = web!("shell.voiceQualityMeasuringDetail");
        assert_eq!(read(&scene).as_deref(), Some(measuring));
        for _ in 0..2 {
            scene.voice_update(Update::Link(1, Some(187), 0.0));
        }
        let words = "Jakość połączenia: średnia, opóźnienie 187 ms.";
        assert_eq!(read(&scene).as_deref(), Some(words));
        // The channel's name beside the clock says nothing more.
        let at = scene.clock_rect().unwrap();
        let line = at.y + 9;
        scene.event(Event::Move(at.x - 20, line), 0);
        assert!(scene.dock_note().is_none());
        assert!(scene.event(Event::Move(at.x + 4, line), 0));
        assert_eq!(scene.dock_note().map(|n| n.1).as_deref(), Some(words));
        assert!(scene.event(Event::Leave, 0));
        assert!(scene.dock_note().is_none());
        // Your screen's words are not the clock.
        scene.voice.as_mut().unwrap().capture(Some(Source::Screen));
        assert!(scene.clock_rect().is_none() && read(&scene).is_none());
    }
    /// The web's line is a button only while it leads back to what goes on
    /// out of view, and otherwise words.
    #[test]
    fn the_line_is_a_button_only_while_it_leads_back() {
        use crate::Cursor;
        use crate::accessibility::Snapshot;
        let mut scene = call(1280, 800);
        let status = Control::Call(Call::Status);
        let line = scene.dock_layout().0[0].1;
        let on = (line.x + 40, line.y + 16);
        let press = |scene: &mut ChatScene| {
            for event in [Event::Move(on.0, on.1), Event::Down, Event::Up] {
                scene.event(event, 0);
            }
        };
        // Tab's stops from the first, once round.
        let stops = |scene: &ChatScene| {
            let first = scene.next(None, false);
            let mut stops = vec![first.unwrap()];
            loop {
                let next = scene.next(stops.last().copied(), false);
                if next == first {
                    return stops;
                }
                stops.push(next.unwrap());
            }
        };
        let read = |scene: &ChatScene| {
            let tree = Snapshot::new(1., None, Some(scene));
            let has = |words: &str, clicks: bool| {
                tree.items.iter().any(|item| {
                    let node = &item.node;
                    let read = if clicks { node.label() } else { node.value() };
                    read == Some(words)
                        && item.node.supports_action(accesskit::Action::Click) == clicks
                        && item.node.bounds().is_some()
                })
            };
            let words = scene.call_words().unwrap();
            (has(&words, false), has(&words, true))
        };
        press(&mut scene);
        assert!(!scene.stage_shown() && scene.focus.focused.is_none());
        assert_eq!(scene.cursor(), Cursor::Default);
        assert!(!stops(&scene).contains(&status));
        assert_eq!(read(&scene), (true, false));
        // The clock says more to a pointer, and is no button either.
        let clock = scene.clock_rect().unwrap();
        for event in [
            Event::Move(clock.x + 4, clock.y + 9),
            Event::Down,
            Event::Up,
        ] {
            scene.event(event, 0);
        }
        assert!(scene.dock_note().is_some() && scene.cursor() == Cursor::Default);
        assert!(!scene.stage_shown() && scene.focus.focused.is_none());
        assert!(stops(&scene).iter().all(|c| !c.rests()));
        // With your screen out it leads back, for all three.
        scene.voice.as_mut().unwrap().capture(Some(Source::Screen));
        assert!(stops(&scene).contains(&status));
        assert_eq!(read(&scene), (false, true));
        press(&mut scene);
        assert!(scene.stage_shown() && scene.focus.focused == Some(status));
        // There it is words again, and the keyboard left on it does nothing.
        assert!(!listed(&scene, Call::Status));
        scene.leave_call_view();
        scene.voice.as_mut().unwrap().capture(None);
        scene.focus.focused = Some(status);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(!scene.stage_shown());
    }
    #[test]
    fn a_link_reading_draws_only_where_it_is_read() {
        let mut scene = call(1280, 800);
        let drawn = |scene: &mut ChatScene, rtt| {
            let mut link = || scene.voice_update(Update::Link(1, Some(rtt), 0.0));
            (0..3).filter(|_| link()).count()
        };
        assert_eq!([40, 45].map(|rtt| drawn(&mut scene, rtt)), [0, 0]);
        assert!(scene.voice_update(Update::Speakers(1, vec!["Mira Lis".into()])));
        // The pointer on the clock reads each new number, and the word that
        // follows it at the second reading.
        let at = scene.clock_rect().unwrap();
        scene.event(Event::Move(at.x + 4, at.y + 9), 0);
        let seen = [50, 60, 420].map(|rtt| drawn(&mut scene, rtt));
        assert_eq!(seen, [1, 1, 2]);
        scene.event(Event::Leave, 0);
        assert_eq!(drawn(&mut scene, 40), 0);
    }
    #[test]
    fn the_clock_draws_only_where_it_is_shown() {
        let mut scene = call(1280, 800);
        scene.call_tick(0);
        assert!(scene.call_tick(1000));
        scene.voice.as_mut().unwrap().capture(Some(Source::Screen));
        assert!(!scene.call_tick(2000));
        scene.voice.as_mut().unwrap().capture(None);
        assert!(scene.call_tick(3000));
        // A phone keeps it in the rail's drawer.
        let mut scene = call(400, 800);
        scene.call_tick(0);
        assert!(!scene.call_tick(1000));
        scene.activate(Menu);
        assert!(scene.call_tick(2000));
        assert_eq!(clock(scene.shell.clock.seconds), "00:02");
    }
    /// Writes one frame as a PPM next to the others of this run.
    pub(crate) fn shot(scene: &ChatScene, name: &str) {
        use std::io::Write;
        let Some(dir) = std::env::var_os("STELLARR_PREVIEW_DIR") else {
            return;
        };
        let (w, h) = (scene.geometry.w, scene.geometry.h);
        let mut surface = Surface::new(w, h);
        scene.draw(&mut surface);
        let path = std::path::PathBuf::from(dir).join(format!("{name}-{w}.ppm"));
        let mut file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
        write!(file, "P6\n{w} {h}\n255\n").unwrap();
        for pixel in surface.pixels().as_chunks::<4>().0 {
            file.write_all(&pixel[..3]).unwrap()
        }
        file.flush().unwrap();
    }
    #[test]
    #[ignore = "writes synthetic dock snapshots to STELLARR_PREVIEW_DIR"]
    fn voice_dock_preview() {
        use crate::language::{Locale, sign_in};
        for (w, h) in [(1280, 800), (680, 680), (320, 700)] {
            let mut scene = call(w, h);
            scene.me_id("Stefan Król".into());
            scene.voice_update(Update::Speakers(1, vec!["Mira Lis".into()]));
            scene.call_tick(0);
            scene.call_tick(83_000);
            shot(&scene, "dock-muted");
            if w < 768 {
                scene.activate(Menu);
            }
            press(&mut scene, Call::Mic);
            shot(&scene, "dock-open");
            scene.voice.as_mut().unwrap().capture(Some(Source::Screen));
            scene.voice.as_mut().unwrap().deafen();
            shot(&scene, "dock-sharing");
            scene.shell.drawer = false;
            scene.voice.as_mut().unwrap().capture(None);
            scene.voice.as_mut().unwrap().deafen();
            for _ in 0..4 {
                scene.voice_update(Update::Link(1, Some(500), 0.1));
            }
            scene.shell.coarse = true;
            scene.relayout();
            if w < 768 {
                scene.activate(Menu);
            }
            shot(&scene, "dock-coarse-poor");
        }
        sign_in(Locale::De);
        let mut scene = call(1280, 800);
        shot(&scene, "dock-de");
        scene.activate(Voice(1));
        shot(&scene, "dock-connecting");
        sign_in(Locale::Pl);
    }
}
