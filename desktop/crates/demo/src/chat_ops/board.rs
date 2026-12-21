use super::*;
mod pads;
use stellarr_client::voice::{
    board::{Board, Edit, Request as R, Sound, View},
    keys::{Bindings, Chord, Refusal, labels},
    memo::Playback,
};

#[derive(Default)]
pub(super) struct State {
    preview: Option<Playback>,
    board: Option<Arc<Board>>,
    pads: pads::Pads,
    next: Option<u64>,
    pending: Option<usize>,
    draft: Option<Bindings>,
    cooldown: u64,
    drop: bool,
}

#[derive(Clone)]
pub(super) enum Step {
    Room(Arc<Board>, usize),
    Play(Arc<Board>, usize),
    Manage(Arc<Board>),
    Edit(Option<Sound>),
    DropFile,
    Save(Option<String>, Option<PathBuf>),
    Remove(Sound),
    Stop,
    Keys(Bindings),
    Record(usize),
}

fn choice(label: impl Into<String>, step: Step) -> Choice {
    (label.into(), Pick::Board(Box::new(step)))
}
fn request(label: impl Into<String>, r: R) -> Choice {
    run(label, Op::Board(Box::new(r)))
}
fn name(s: &Sound) -> String {
    format!(
        "{}  {}  ·  {:.1} s",
        s.glyph,
        s.name,
        s.trim_end_seconds - s.trim_start_seconds
    )
}
fn yes(v: bool) -> &'static str {
    if v {
        tr!("wł.", "on", "ein")
    } else {
        tr!("wył.", "off", "aus")
    }
}

impl ChatScene {
    pub(crate) fn sound_menu(&mut self, keys: bool) {
        self.shell.pop.board = false;
        let Some(v) = self.voice.as_mut() else { return };
        v.stop_probe();
        v.talk(false);
        v.monitor(false);
        self.shell.media_open = false;
        self.shell.sound_page = None;
        self.shell.devices_open = false;
        if keys {
            self.tools.bindings(v.keys.clone())
        } else {
            self.tools.show(
                tr!("Tablica dźwięków", "Soundboard", "Soundboard"),
                "",
                vec![request(tr!("Odśwież", "Refresh", "Aktualisieren"), R::Load)],
            );
            self.choose(0);
        }
    }
    pub(super) fn refresh_board(&mut self, board: Board) {
        let mut pads = std::mem::take(&mut self.tools.board.pads);
        pads.refreshed();
        let cooldown = self.tools.board.cooldown;
        self.board_view(View::Board(board));
        self.tools.board.pads = pads;
        self.tools.board.cooldown = cooldown;
    }
    pub(super) fn board_view(&mut self, view: View) {
        let Some(v) = self.voice.as_mut() else { return };
        let t = &mut self.tools;
        match view {
            View::Board(board) => {
                let b = Arc::new(board);
                let mut items = vec![
                    choice(
                        tr!("Zatrzymaj u mnie", "Stop locally", "Lokal stoppen"),
                        Step::Stop,
                    ),
                    request(
                        tr!("Mój dźwięk wejścia", "My join sound", "Mein Beitrittston"),
                        R::Arrivals,
                    ),
                ];
                if b.can_manage {
                    items.push(choice(
                        tr!(
                            "Zarządzaj tablicą",
                            "Manage soundboard",
                            "Soundboard verwalten"
                        ),
                        Step::Manage(b.clone()),
                    ))
                }
                let hint = if !b.can_play {
                    tr!(
                        "Brak uprawnienia do odtwarzania na kanale.",
                        "You cannot play sounds in this channel.",
                        "Keine Wiedergaberechte in diesem Kanal."
                    )
                } else if !v.connected || v.direct().is_some() {
                    tr!(
                        "Dołącz do kanału głosowego, aby grać dla innych.",
                        "Join a voice channel to play for others.",
                        "Für andere im Sprachkanal abspielen."
                    )
                } else {
                    tr!(
                        "Odsłuch lub gra dla kanału.",
                        "Preview or play for channel.",
                        "Vorschau oder im Kanal abspielen."
                    )
                };
                items.extend(
                    b.sounds
                        .iter()
                        .enumerate()
                        .map(|(i, s)| choice(name(s), Step::Room(b.clone(), i))),
                );
                items.push(request(
                    tr_fmt!(
                        "Słyszę wejścia  ·  {}",
                        "Hear join sounds  ·  {}",
                        "Beitrittstöne hören  ·  {}",
                        yes(v.board_arrivals())
                    ),
                    R::Audible(!v.board_arrivals()),
                ));
                items.push(request(tr!("Odśwież", "Refresh", "Aktualisieren"), R::Load));
                t.show(
                    tr!("Tablica dźwięków", "Soundboard", "Soundboard"),
                    hint,
                    items,
                );
                t.board.board = Some(b);
                t.watch = Some(stellarr_client::live::Target::Soundboard);
            }
            View::Library(l) => {
                let mut items = vec![
                    request(
                        tr!(
                            "Wyłącz mój dźwięk wejścia",
                            "Disable my join sound",
                            "Meinen Beitrittston ausschalten"
                        ),
                        R::Choose(String::new()),
                    ),
                    choice(
                        tr!("Zatrzymaj odsłuch", "Stop preview", "Vorschau stoppen"),
                        Step::Stop,
                    ),
                ];
                for group in l.servers {
                    for s in group.sounds {
                        let checked = if Some(&s.id) == l.selected_id.as_ref() {
                            "✓ "
                        } else {
                            ""
                        };
                        items.push(request(
                            tr_fmt!(
                                "{checked}Wybierz  ·  {}  ·  {}",
                                "{checked}Select  ·  {}  ·  {}",
                                "{checked}Wählen  ·  {}  ·  {}",
                                s.name,
                                group.server_name
                            ),
                            R::Choose(s.id.clone()),
                        ));
                        items.push(request(
                            tr_fmt!(
                                "Odsłuchaj  ·  {}",
                                "Preview  ·  {}",
                                "Vorschau  ·  {}",
                                name(&s)
                            ),
                            R::Preview(s.id, true),
                        ));
                    }
                }
                items.push(request(
                    tr!(
                        "Wróć do tablicy",
                        "Back to soundboard",
                        "Zurück zum Soundboard"
                    ),
                    R::Load,
                ));
                t.show(
                    tr!("Mój dźwięk wejścia", "My join sound", "Mein Beitrittston"),
                    tr!(
                        "Do 5 s · na każdym serwerze.",
                        "Up to 5 s · on every server.",
                        "Bis 5 s · auf jedem Server."
                    ),
                    items,
                );
            }
            View::Preview(pcm) => match v.board_preview(pcm) {
                Ok(local) => {
                    t.board.preview = local;
                    t.hint = tr!(
                        "Odsłuch lokalny · bez wysyłania",
                        "Local preview · no transmission",
                        "Lokale Vorschau · ohne Übertragung"
                    )
                    .into()
                }
                Err(e) => t.error = language::worker_message(e).into(),
            },
            View::Keys(keys) => {
                v.talk(false);
                v.keys = keys.clone();
                t.bindings(keys);
                t.hint = tr!(
                    "Zapisano na koncie.",
                    "Saved to account.",
                    "Im Konto gespeichert."
                )
                .into()
            }
            View::Volume(level) => {
                v.board_settings(level, v.board_arrivals());
                t.board.pads.saved();
            }
            View::Audible(on) => {
                v.board_settings(v.board_volume(), on);
                if let Some(board) = t.board.board.take() {
                    self.board_view(View::Board((*board).clone()))
                }
            }
        }
    }
    pub(super) fn board_pick(&mut self, step: Step) -> Option<R> {
        let t = &mut self.tools;
        let v = self.voice.as_mut()?;
        match step {
            Step::Room(b, i) => {
                let s = &b.sounds[i];
                let mut items = vec![
                    request(
                        tr!(
                            "Odsłuchaj tylko u mnie",
                            "Preview locally",
                            "Nur lokal anhören"
                        ),
                        R::Preview(s.id.clone(), false),
                    ),
                    choice(
                        tr!("Zatrzymaj u mnie", "Stop locally", "Lokal stoppen"),
                        Step::Stop,
                    ),
                ];
                if b.can_play && v.connected && v.direct().is_none() {
                    items.push(choice(
                        tr!("Zagraj na kanale", "Play in channel", "Im Kanal abspielen"),
                        Step::Play(b.clone(), i),
                    ));
                }
                if b.can_manage {
                    items.push(choice(
                        tr!(
                            "Edytuj nazwę, symbol i fragment",
                            "Edit name, symbol and clip",
                            "Name, Symbol und Ausschnitt ändern"
                        ),
                        Step::Edit(Some(s.clone())),
                    ));
                    for (up, label) in [
                        (true, tr!("Przesuń wyżej", "Move up", "Nach oben")),
                        (false, tr!("Przesuń niżej", "Move down", "Nach unten")),
                    ] {
                        if up && i > 0 || !up && i + 1 < b.sounds.len() {
                            let mut ids = b.sounds.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
                            ids.swap(i, if up { i - 1 } else { i + 1 });
                            items.push(request(label, R::Order(ids)));
                        }
                    }
                    items.push(choice(
                        tr!("Usuń…", "Delete…", "Löschen…"),
                        Step::Remove(s.clone()),
                    ));
                }
                items.push(request(
                    tr!(
                        "Wróć do tablicy",
                        "Back to soundboard",
                        "Zurück zum Soundboard"
                    ),
                    R::Load,
                ));
                t.show(name(s), "", items);
            }
            Step::Play(b, i) => match v.board_play(&b.sounds[i].id, &b) {
                Ok(()) => {
                    t.error.clear();
                    t.hint = tr!(
                        "Wysłano prośbę odtworzenia.",
                        "Playback requested.",
                        "Wiedergabe angefordert."
                    )
                    .into();
                    t.board.cooldown = 0;
                }
                Err(e) => t.error = language::worker_message(e).into(),
            },
            Step::Manage(b) => {
                let rules = &b.settings;
                t.show(
                    tr!(
                        "Zarządzaj tablicą",
                        "Manage soundboard",
                        "Soundboard verwalten"
                    ),
                    tr!(
                        "Wybierz dźwięk na tablicy, aby zmienić jego kolejność.",
                        "Choose a sound to change its position.",
                        "Ton zum Verschieben auswählen."
                    ),
                    vec![
                        choice(
                            tr!(
                                "Dodaj plik dźwiękowy",
                                "Add audio file",
                                "Audiodatei hinzufügen"
                            ),
                            Step::DropFile,
                        ),
                        request(
                            tr_fmt!(
                                "Wszyscy mogą grać  ·  {}",
                                "Anyone can play  ·  {}",
                                "Alle dürfen abspielen  ·  {}",
                                yes(rules.everyone_can_play)
                            ),
                            R::Rules(!rules.everyone_can_play, rules.rate_limited),
                        ),
                        request(
                            tr_fmt!(
                                "Odstęp 5 s  ·  {}",
                                "5 s cooldown  ·  {}",
                                "5 s Pause  ·  {}",
                                yes(rules.rate_limited)
                            ),
                            R::Rules(rules.everyone_can_play, !rules.rate_limited),
                        ),
                        request(
                            tr!(
                                "Wróć do tablicy",
                                "Back to soundboard",
                                "Zurück zum Soundboard"
                            ),
                            R::Load,
                        ),
                    ],
                );
            }
            Step::Stop => {
                t.board.preview = None;
                v.board_stop();
                t.hint = tr!(
                    "Odtwarzanie zatrzymane.",
                    "Playback stopped.",
                    "Wiedergabe gestoppt."
                )
                .into()
            }
            Step::DropFile => {
                t.show(
                    tr!(
                        "Upuść plik w oknie",
                        "Drop a file here",
                        "Datei hier ablegen"
                    ),
                    tr!(
                        "WAV, MP3, Ogg, WebM, M4A, AAC · do 60 s i 8 MiB.",
                        "WAV, MP3, Ogg, WebM, M4A, AAC · up to 60 s and 8 MiB.",
                        "WAV, MP3, Ogg, WebM, M4A, AAC · bis 60 s und 8 MiB."
                    ),
                    vec![request(
                        tr!(
                            "Wróć do tablicy",
                            "Back to soundboard",
                            "Zurück zum Soundboard"
                        ),
                        R::Load,
                    )],
                );
                t.board.drop = true;
            }
            Step::Edit(sound) => t.sound_form(sound, None),
            Step::Remove(s) => t.show(
                tr!(
                    "Usunąć dźwięk z serwera?",
                    "Delete sound from server?",
                    "Ton vom Server löschen?"
                ),
                &s.name,
                vec![
                    request(web!("friends.cancel"), R::Load),
                    request(
                        tr!(
                            "Usuń dla wszystkich",
                            "Delete for everyone",
                            "Für alle löschen"
                        ),
                        R::Remove(s.id),
                    ),
                ],
            ),
            Step::Save(id, path) => {
                let field = |i: usize| t.form.fields[i].body.trim();
                let (Ok(start_ms), Ok(end_ms)) = (field(2).parse(), field(3).parse()) else {
                    t.error = tr!(
                        "Podaj czas w milisekundach.",
                        "Enter time in milliseconds.",
                        "Zeit in Millisekunden eingeben."
                    )
                    .into();
                    return None;
                };
                let edit = Edit {
                    name: field(0).into(),
                    glyph: field(1).into(),
                    start_ms,
                    end_ms,
                };
                return Some(if let Some(id) = id {
                    R::Change(id, edit)
                } else {
                    R::Create(path?, edit)
                });
            }
            Step::Keys(keys) => t.bindings(keys),
            Step::Record(i) => {
                t.board.pending = Some(i);
                t.error.clear();
                t.hint = tr!(
                    "Skrót · Esc wróć · ⌫ usuń",
                    "Shortcut · Esc back · ⌫ clear",
                    "Taste · Esc zurück · ⌫ löschen"
                )
                .into();
            }
        }
        None
    }
    pub(super) fn board_drop(&mut self, e: &Event) -> bool {
        if self.tools.board.pending.is_some() && matches!(e, Event::Text(_) | Event::Preedit(_)) {
            return true;
        }
        if self.tools.board.drop
            && let Event::Drop(path) = e
        {
            self.tools.sound_form(None, Some(path.clone()));
            return true;
        }
        if matches!(e, Event::Blur) {
            self.tools.board.pending = None;
            self.tools.board.preview = None
        }
        false
    }
    pub(crate) fn board_frame(&self) -> Option<u64> {
        self.tools
            .board
            .next
            .into_iter()
            .chain(self.call_frame())
            .min()
    }
    pub(crate) fn board_tick(&mut self, now: u64) -> bool {
        let t = &mut self.tools;
        t.board.next = None;
        if t.board.board.is_some() {
            if let Some(voice) = &self.voice {
                if voice.board_animating() {
                    t.board.next = Some(now + 40)
                } else if voice.board_cooldown() > 0 {
                    t.board.next = Some(now + 250)
                }
            }
            return false;
        }
        if let Some(p) = &mut t.board.preview {
            if let Some(done) = p.poll() {
                t.board.preview = None;
                t.hint = tr!("Koniec odsłuchu.", "Preview finished.", "Vorschau beendet.").into();
                if let Err(e) = done {
                    t.error = language::worker_message(e).into()
                }
            }
            return true;
        }
        if !t
            .choices
            .iter()
            .any(|(_, p)| matches!(p,Pick::Board(s) if matches!(**s,Step::Play(..))))
        {
            return false;
        }
        let remaining = self.voice.as_ref().map_or(0, |v| v.board_cooldown());
        if remaining > 0 {
            t.board.next = Some(now + 250)
        }
        if t.board.cooldown != remaining {
            t.board.cooldown = remaining;
            t.hint = if remaining == 0 {
                tr!(
                    "Możesz zagrać ponownie.",
                    "You can play again.",
                    "Wiedergabe wieder möglich."
                )
                .into()
            } else {
                tr_fmt!(
                    "Kolejny dźwięk za {remaining} s",
                    "Next sound in {remaining} s",
                    "Nächster Ton in {remaining} s"
                )
            };
            return true;
        }
        false
    }
    pub fn block_talk(&self) -> bool {
        self.shell.card.is_some() || self.tools.is_open() || self.social.private_fields()
    }
    pub fn record_key(&mut self, c: &Chord) -> bool {
        let t = &mut self.tools;
        let Some(i) = t.board.pending else {
            return false;
        };
        // Modifiers alone do not make a chord; the main key is still to come.
        if ["Shift", "Control", "Alt", "Meta"].iter().any(|m| {
            c.code
                .strip_prefix(m)
                .is_some_and(|s| s == "Left" || s == "Right")
        }) {
            return true;
        }
        if let Some(mut keys) = t.board.draft.clone() {
            let clear = matches!(c.code.as_str(), "Backspace" | "Delete");
            if c.code == "Escape" {
                t.bindings(keys)
            } else if let Err(e) = keys.assign(i, (!clear).then(|| c.clone())) {
                // As on the web, a refused chord leaves the recording open.
                t.error = match e {
                    Refusal::NeedsModifier => web!("keybinds.needsModifier").into(),
                    Refusal::Reserved => web!("keybinds.reserved").into(),
                    Refusal::Conflict(n) => tr_fmt!(
                        "Ta kombinacja jest już przypisana do: {}.",
                        "That shortcut is already assigned to: {}.",
                        "Diese Verknüpfung ist bereits zugeordnet: {}.",
                        labels()[n]
                    ),
                }
            } else {
                t.bindings(keys);
                t.selected = i;
            }
        }
        true
    }
}
impl Tools {
    fn bindings(&mut self, b: Bindings) {
        let mut items = labels()
            .iter()
            .enumerate()
            .map(|(i, name)| choice(format!("{name}  ·  {}", b.label(i)), Step::Record(i)))
            .collect::<Vec<_>>();
        items.push(request(
            tr!(
                "Zapisz skróty na koncie",
                "Save shortcuts to account",
                "Tasten im Konto speichern"
            ),
            R::Bindings(b.clone()),
        ));
        items.push(choice(
            web!("keybinds.reset"),
            Step::Keys(Bindings::default()),
        ));
        self.show(
            tr!("Skróty głosowe", "Voice shortcuts", "Sprachtasten"),
            tr!(
                "Wybierz, przypisz i zapisz.",
                "Choose, assign and save.",
                "Auswählen, zuweisen und speichern."
            ),
            items,
        );
        self.board.draft = Some(b);
    }
    fn sound_form(&mut self, s: Option<Sound>, path: Option<PathBuf>) {
        let mut items = [
            web!("srv.audit.f.name"),
            "Symbol",
            tr!("Od (ms)", "Start (ms)", "Von (ms)"),
            tr!("Do (ms)", "End (ms)", "Bis (ms)"),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, n)| (n.into(), Pick::Field(i)))
        .collect::<Vec<_>>();
        items.push(choice(
            if path.is_some() {
                tr!(
                    "Prześlij plik i dodaj dźwięk",
                    "Upload file and add sound",
                    "Datei hochladen und Ton hinzufügen"
                )
            } else {
                web!("common.saveChanges")
            },
            Step::Save(s.as_ref().map(|s| s.id.clone()), path.clone()),
        ));
        self.show(
            tr!(
                "Fragment · 150–15 000 ms",
                "Clip · 150–15,000 ms",
                "Ausschnitt · 150–15.000 ms"
            ),
            path.as_ref()
                .and_then(|p| p.file_name()?.to_str())
                .unwrap_or(""),
            items,
        );
        let values = s.map_or_else(
            || ["".into(), "♪".into(), "0".into(), "1000".into()],
            |s| {
                [
                    s.name,
                    s.glyph,
                    format!("{:.0}", s.trim_start_seconds * 1000.),
                    format!("{:.0}", s.trim_end_seconds * 1000.),
                ]
            },
        );
        self.form.fields = values
            .into_iter()
            .map(|body| Draft {
                caret: body.len(),
                body,
                ..Default::default()
            })
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::voice::{Update, board::Rules, fixture};
    fn scene(w: u32, h: u32) -> ChatScene {
        let mut s =
            ChatScene::connected(w, h, "Stellarr".into(), "QA".into(), vec!["Ognisko".into()]);
        let mut v = fixture();
        v.select(Some(0));
        v.update(Update::Connected(1));
        s.voice = Some(v);
        s
    }
    fn sounds() -> Board {
        Board {
            can_play: true,
            can_manage: true,
            settings: Rules {
                everyone_can_play: true,
                rate_limited: true,
            },
            sounds: ["Oklaski", "Dzwonek", "Powitanie"]
                .into_iter()
                .enumerate()
                .map(|(i, name)| Sound {
                    id: format!("clip-{i}"),
                    name: name.into(),
                    glyph: ["👏", "🔔", "👋"][i].into(),
                    url: "/assets/abc".into(),
                    duration_seconds: 2.,
                    trim_start_seconds: 0.,
                    trim_end_seconds: 1.75,
                })
                .collect(),
        }
    }
    #[test]
    fn voice_board_assignment_and_mute_consent() {
        let mut s = scene(1100, 680);
        s.event(Event::Key(Key::VoiceCommand(0)), 0);
        assert!(s.voice.as_ref().unwrap().muted && s.shell.media_open);
        s.voice.as_mut().unwrap().mute();
        s.event(Event::Key(Key::VoiceCommand(0)), 0);
        assert!(s.voice.as_ref().unwrap().muted);
        s.event(Event::Key(Key::VoiceCommand(0)), 0);
        assert!(!s.voice.as_ref().unwrap().muted);
        s.sound_menu(true);
        s.choose(2);
        let mut key = Bindings::default().0[0].clone().unwrap();
        assert!(s.record_key(&key));
        assert!(!s.tools.error.is_empty());
        key.code = "KeyG".into();
        assert!(s.record_key(&key));
        assert!(s.voice.as_ref().unwrap().keys.0[2].is_none());
        s.choose(5);
        assert!(
            matches!(s.take_action(),Some(Action::Chat(_,Op::Board(r))) if matches!(*r,R::Bindings(_)))
        );
    }
    #[test]
    fn voice_board_permission_deaf_and_cooldown() {
        let mut s = scene(320, 480);
        s.board_view(View::Board(sounds()));
        s.choose(3);
        s.choose(2);
        assert!(s.voice.as_ref().unwrap().board_cooldown() > 0);
        s.tick(10);
        assert!(s.board_frame().is_some());
        s.choose(2);
        assert!(!s.tools.error.is_empty());
        let mut b = sounds();
        b.can_play = false;
        b.can_manage = false;
        s.board_view(View::Board(b));
        s.choose(2);
        assert_eq!(s.tools.choices.len(), 4);
        let v = s.voice.as_mut().unwrap();
        v.deafen();
        assert!(v.deaf && v.muted)
    }
    #[test]
    fn voice_board_grid_search_navigation_and_touch_volume() {
        let mut s = scene(320, 300);
        s.board_view(View::Board(sounds()));
        s.event(Event::Text("dzw".into()), 0);
        s.event(Event::Key(Key::Down), 1);
        s.event(Event::Key(Key::Enter), 2);
        assert!(s.voice.as_ref().unwrap().board_cooldown() > 0);
        s.event(Event::Key(Key::Escape), 3);
        assert!(!s.tools.is_open());
        s.board_view(View::Board(sounds()));
        s.event(Event::Tab { reverse: false }, 4);
        s.event(Event::Key(Key::Left), 5);
        assert!(matches!(s.take_action(),Some(Action::Chat(_,Op::Board(r))) if *r==R::Volume(95)));
        s.chat_result(0, ResultView::Board(Box::new(View::Volume(95))));
        assert_eq!(s.voice.as_ref().unwrap().board_volume(), 95);
        assert!(s.pad_touch(100, 50));
        s.event(Event::Down, 6);
        s.event(Event::Leave, 7);
        s.event(Event::Up, 8);
        assert!(s.take_action().is_none());
    }
    #[test]
    #[ignore = "writes native previews with static board data"]
    fn voice_board_preview() {
        use std::io::Write;
        let dir = PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
        for (w, h) in [(320, 560), (1100, 680)] {
            let mut s = scene(w, h);
            for n in ["board", "clip", "bindings", "voice-settings"] {
                match n {
                    "board" => {
                        let mut board = sounds();
                        for (i, (glyph, name)) in [
                            ("🌧", "Deszcz"),
                            ("🚪", "Pukanie"),
                            ("🐸", "Żaba"),
                            ("💧", "Kropla"),
                            ("🍂", "Liście"),
                            ("💨", "Wiatr"),
                            ("🌊", "Fale"),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            let mut sound = board.sounds[0].clone();
                            sound.id = format!("clip-{}", i + 3);
                            sound.glyph = glyph.into();
                            sound.name = name.into();
                            board.sounds.push(sound);
                        }
                        s.board_view(View::Board(board));
                        use std::time::{Duration, Instant};
                        s.voice.as_mut().unwrap().update(Update::RoomClip(
                            1,
                            "clip-1".into(),
                            Instant::now() - Duration::from_secs(2),
                            Duration::from_secs(5),
                        ));
                    }
                    "clip" => s.choose(3),
                    "bindings" => s.sound_menu(true),
                    _ => {
                        s.tools = Tools::default();
                        s.leave_voice();
                        s.setting_request(4);
                    }
                }
                let mut surface = Surface::new(w, h);
                s.draw(&mut surface);
                let mut file = std::io::BufWriter::new(
                    std::fs::File::create(dir.join(format!("{n}-{w}.ppm"))).unwrap(),
                );
                write!(file, "P6\n{w} {h}\n255\n").unwrap();
                for pixel in surface.pixels().as_chunks::<4>().0 {
                    file.write_all(&pixel[..3]).unwrap()
                }
                file.flush().unwrap();
            }
        }
    }
}
