use super::*;
use stellarr_client::chat_ops::integration::{Card, Integration};

pub(super) fn tag(kind: Integration) -> &'static str {
    match kind {
        Integration::Bot => "Bot",
        Integration::Webhook => "Webhook",
    }
}
impl Row {
    pub(crate) fn tag(&self) -> Option<&'static str> {
        self.wire()?.integration.as_ref().map(|i| tag(i.kind))
    }
}
impl ChatScene {
    /// The author name or face under the pointer in row `i`.
    pub(crate) fn author_target(&self, i: usize) -> Option<Rect> {
        let (x, y) = self.pointer?;
        let places = self.author_places(i)?;
        places.into_iter().find(|r| r.contains(x, y))
    }
    /// The author's face and name over row `i`, where they open a card.
    pub(crate) fn author_places(&self, i: usize) -> Option<[Rect; 2]> {
        let front = self.front();
        let row = front.messages.get(i)?;
        if row.grouped || row.remote.is_none() || row.system() {
            return None;
        }
        let style = front.style;
        let top = front.row_y(i) + row.author_top(style) as i32;
        let name = Rect::new(
            front.text(),
            top,
            view::name_face(row).width(row.name()).min(front.column),
            24,
        );
        let face = Rect::new(
            front.left(),
            front.row_y(i) + row.face_top(style) as i32,
            40,
            40,
        );
        Some([face, name])
    }
    pub(crate) fn author_card(&mut self, i: usize) -> bool {
        let Some(anchor) = self.author_target(i) else {
            return false;
        };
        let row = &self.front().messages[i];
        let Some(meta) = &row.remote else {
            return false;
        };
        if let Some(tag) = row.tag() {
            self.tools.show(
                format!("{tag} · {}", meta.name),
                "",
                vec![run(
                    tr!("Odśwież", "Refresh", "Aktualisieren"),
                    Op::Integration(meta.id.clone()),
                )],
            );
            self.choose(0);
            return true;
        }
        let Some(index) = self
            .shell
            .members
            .iter()
            .position(|m| m.id == meta.author_id)
        else {
            return false;
        };
        self.show_profile(index, anchor);
        true
    }
    pub(super) fn integration_answer(&mut self, card: Card) {
        let Some((_, Pick::Run(Op::Integration(id)))) = self.tools.choices.get(self.tools.selected)
        else {
            return;
        };
        if !self.room().messages.iter().filter_map(Row::wire).any(|m| {
            m.id == *id
                && m.author.id == card.id
                && m.integration.as_ref().map(|i| i.kind) == Some(card.kind)
        }) {
            self.tools.error = tr!(
                "Wiadomość jest już niedostępna.",
                "Message no longer available.",
                "Nachricht nicht mehr verfügbar."
            )
            .into();
            return;
        }
        let mut rows = Vec::new();
        let w = self.geometry.w;
        let info = admin::bots::info;
        info(
            &mut rows,
            match card.kind {
                Integration::Bot => tr!(
                    "Bot odpowiada na polecenia. Ich treść trafia do operatora.",
                    "The bot replies to commands. Its operator receives their content.",
                    "Der Bot beantwortet Befehle. Der Betreiber erhält ihren Inhalt."
                ),
                Integration::Webhook => tr!(
                    "Wiadomości publikuje zewnętrzna usługa.",
                    "An external service posts these messages.",
                    "Ein externer Dienst sendet die Nachrichten."
                ),
            },
            w,
        );
        if !card.active {
            info(
                &mut rows,
                tr!(
                    "Integracja nieaktywna",
                    "Integration inactive",
                    "Integration inaktiv"
                ),
                w,
            );
        }
        if card.kind == Integration::Bot {
            if let Some(slug) = card.slug {
                info(
                    &mut rows,
                    &tr_fmt!(
                        "Katalog · {slug}",
                        "Directory · {slug}",
                        "Verzeichnis · {slug}"
                    ),
                    w,
                );
            }
            if let Some(op) = card.operator {
                info(
                    &mut rows,
                    &tr_fmt!("Operator · {}", "Operator · {}", "Betreiber · {}", op.name),
                    w,
                );
                if let Some(url) = stellarr_client::chat_ops::safe_link(&op.url) {
                    rows.push((url.clone(), Pick::IntegrationLink(url)));
                } else {
                    info(&mut rows, &op.url, w);
                }
            }
        }
        self.tools
            .show(format!("{} · {}", tag(card.kind), card.name), "", rows);
    }
}
