use super::*;

impl Sheet {
    fn pair(&mut self, r: Rect, label: &str, value: &str) -> i32 {
        let key = if r.width > 420 { 185 } else { r.width / 2 };
        let y = self.note(r.x, r.y, key.saturating_sub(8), label);
        let x = r.x + key as i32;
        let w = r.width - key;
        let mut top = r.y;
        for line in wrap(value, 14, w.max(1)) {
            self.item(Rect::new(x, top, w, 21), Style::Value, line, None);
            top += 21
        }
        y.max(top) + 8
    }
    pub(super) fn details(&mut self, t: &Tools, a: &Wizard, x: i32, w: u32, primary: usize) -> i32 {
        let mut y = 24;
        let heading = if a.page == Some(Progress) {
            a.job.as_ref().map_or(t.title.as_str(), |j| j.name.as_str())
        } else {
            t.title.as_str()
        };
        self.item(Rect::new(x, y, w, 26), Style::Heading, heading, None);
        y += 40;
        let pair = |s: &mut Self, y: i32, label: &str, value: &str| {
            s.pair(Rect::new(x, y, w, 0), label, value)
        };
        match a.page.unwrap() {
            Sources => {
                let sources = &a.sources.as_ref().unwrap().servers;
                if sources.is_empty() {
                    y = self.note(
                        x,
                        y,
                        w,
                        tr!(
                            "Nie znaleziono serwerów. Dodaj bota i odśwież listę.",
                            "No servers found. Add the bot and refresh the list.",
                            "Keine Server gefunden. Bot hinzufügen und Liste aktualisieren."
                        ),
                    ) + 12;
                }
                for (i, c) in sources.iter().enumerate() {
                    self.item(
                        Rect::new(x, y, w, 39),
                        Style::Radio(c.id == a.source),
                        &c.name,
                        Some(i),
                    );
                    y += 42
                }
                for step in [Install, Fetch] {
                    let i = index(t, step).unwrap();
                    self.item(
                        Rect::new(x, y, w, 38),
                        Style::Link,
                        &t.choices[i].0,
                        Some(i),
                    );
                    y += 40
                }
            }
            Review => {
                let p = a.preview.as_ref().unwrap();
                y = pair(self, y, "Discord", &p.name);
                y = pair(self, y, "Stellarr", a.name.body.trim());
                let names = p
                    .channels
                    .iter()
                    .filter(|c| a.selected.contains(&c.id))
                    .map(|c| c.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                y = pair(self, y, tr!("Kanały", "Channels", "Kanäle"), &names);
                let history = match a.history.as_ref().unwrap() {
                    Mode::Structure => tr!(
                        "Sama struktura kanałów",
                        "Channel structure only",
                        "Nur Kanalstruktur"
                    ),
                    Mode::All => tr!(
                        "Cała dostępna historia",
                        "All available history",
                        "Gesamter Verlauf"
                    ),
                    Mode::Since { .. } => &a.date,
                };
                y = pair(
                    self,
                    y,
                    tr!(
                        "Historia wiadomości",
                        "Message history",
                        "Nachrichtenverlauf"
                    ),
                    history,
                );
                if !matches!(a.history, Some(Mode::Structure)) && a.threads {
                    y = pair(
                        self,
                        y,
                        tr!("Wątki", "Threads", "Threads"),
                        tr!("Uwzględnione", "Included", "Enthalten"),
                    )
                }
                y=self.note(x,y+10,w,tr!("Import utworzy prywatny serwer Stellarr. Sprawdź nazwę i wybrane kanały.","Import creates a private Stellarr server. Check the name and selected channels.","Der Import erstellt einen privaten Stellarr-Server. Prüfe den Namen und die Kanäle."));
                if !matches!(a.history, Some(Mode::Structure)) {
                    y = self.note(
                        x,
                        y + 10,
                        w,
                        tr!(
                            "Po imporcie możesz uzupełnić załączniki w raporcie. Ponownie podaj token bota.",
                            "After import, enter the bot token again in the report to restore attachments.",
                            "Gib nach dem Import im Bericht erneut den Bot-Token ein, um Anhänge wiederherzustellen."
                        ),
                    )
                }
            }
            Progress => {
                if let Some(j) = &a.job {
                    self.item(Rect::new(x, y, w, 24), Style::Caption, &t.title, None);
                    y += 32;
                    if j.state == State::Running {
                        if let Some(total) = j.total_sources.filter(|v| *v > 0) {
                            let filled = (w as u128 * u128::from(j.completed_sources.min(total))
                                / u128::from(total))
                                as u32;
                            self.item(Rect::new(x, y, w, 7), Style::Divider, "", None);
                            self.item(Rect::new(x, y, filled, 7), Style::Meter, "", None);
                            y += 22;
                        }
                        y=self.note(x,y,w,tr!("Możesz zamknąć okno. Import będzie trwał na serwerze.","You can close this window. The import continues on the server.","Du kannst dieses Fenster schließen. Der Import läuft auf dem Server weiter."))+12
                    }
                    if let Some(err) = &j.error {
                        y = self.note(x, y, w, problem(err)) + 10
                    }
                    if j.state != State::Completed {
                        y = pair(
                            self,
                            y,
                            tr!("Źródła", "Sources", "Quellen"),
                            &format!(
                                "{} / {}",
                                j.completed_sources,
                                j.total_sources.map_or("…".into(), |n| n.to_string())
                            ),
                        );
                    }
                    y = pair(
                        self,
                        y,
                        tr!("Kanały", "Channels", "Kanäle"),
                        &j.channels_imported.to_string(),
                    );
                    y = pair(
                        self,
                        y,
                        tr!("Sekcje", "Sections", "Bereiche"),
                        &j.sections_imported.to_string(),
                    );
                    if let Some(r) = &j.report {
                        if j.history_requested {
                            for (label, n) in [
                                (tr!("Wiadomości", "Messages", "Nachrichten"), r.messages),
                                (
                                    tr!("Pominięte", "Skipped", "Übersprungen"),
                                    r.skipped_messages,
                                ),
                                (
                                    tr!("Brakujące pliki", "Missing files", "Fehlende Dateien"),
                                    r.messages_missing_attachments,
                                ),
                                (
                                    tr!("Oczekujące", "Pending", "Ausstehend"),
                                    j.pending_attachments,
                                ),
                            ] {
                                y = pair(self, y, label, &n.to_string())
                            }
                        } else {
                            y = self.note(
                                x,
                                y,
                                w,
                                tr!(
                                    "Zaimportowano tylko strukturę.",
                                    "Only the channel structure was imported.",
                                    "Nur die Kanalstruktur wurde importiert."
                                ),
                            ) + 8
                        }
                    }
                    if j.state == State::Failed || j.pending_attachments > 0 {
                        y=self.note(x,y+8,w,tr!("Aby wznowić, pozostaw bota na serwerze Discord i ponownie podaj jego token.","To resume, keep the bot on the Discord server and enter its token again.","Lass den Bot zum Fortsetzen auf dem Discord-Server und gib seinen Token erneut ein."))+10;
                    } else if j.state == State::Completed {
                        y = self.note(
                            x,
                            y + 8,
                            w,
                            tr!(
                                "Możesz teraz usunąć bota z serwera Discord.",
                                "You can now remove the bot from the Discord server.",
                                "Du kannst den Bot jetzt vom Discord-Server entfernen."
                            ),
                        ) + 10;
                    }
                }
                for (i, (text, _)) in t.choices.iter().enumerate().take(t.choices.len() - 1) {
                    if i != primary {
                        self.item(Rect::new(x, y, w, 38), Style::Link, text, Some(i));
                        y += 40
                    }
                }
            }
            Resume => {
                y = self.note(x, y, w, &a.job.as_ref().unwrap().name) + 14;
                y = self.note(
                    x,
                    y,
                    w,
                    tr!(
                        "Token otrzyma serwer Stellarr.",
                        "Your Stellarr server receives the token.",
                        "Dein Stellarr-Server erhält den Token."
                    ),
                ) + 16;
                self.item(Rect::new(x, y, w, 22), Style::Caption, &t.hint, None);
                self.item(
                    Rect::new(x, y + 28, w, 44),
                    Style::Input,
                    &t.edit.body,
                    Some(0),
                );
                y += 72;
            }
            Discard => {
                y = self.note(x, y, w, &a.job.as_ref().unwrap().name) + 12;
                y = self.note(
                    x,
                    y,
                    w,
                    tr!(
                        "Utracisz postęp importu. Tej operacji nie można cofnąć.",
                        "This permanently deletes import progress.",
                        "Der Importfortschritt wird unwiderruflich gelöscht."
                    ),
                )
            }
            _ => unreachable!(),
        }
        y + 22
    }
}
