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
        self.wire()?.integration.map(tag)
    }
}
impl ChatScene {
    pub(crate) fn author_card(&mut self, i: usize) -> bool {
        let Some((x, y)) = self.pointer else {
            return false;
        };
        let row = &self.room().messages[i];
        if row.grouped {
            return false;
        }
        let Some(meta) = &row.remote else {
            return false;
        };
        let top = self.row_y(i) + row.day_inset() as i32 + 9 + 22 * i32::from(row.reply.is_some());
        let left = self.geometry.viewport.x + self.geometry.padding();
        let name = Rect::new(
            left + 52,
            top,
            stellarr_ui::text::author_width(row.name()).min(self.geometry.column()),
            22,
        );
        let face = Rect::new(left, top + 2, 40, 40);
        if !name.contains(x, y) && !(row.tag().is_some() && face.contains(x, y)) {
            return false;
        }
        if let Some(tag) = row.tag() {
            self.tools.show(
                format!("{tag} · {}", meta.name),
                "",
                vec![run("Odśwież", Op::Integration(meta.id.clone()))],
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
        self.show_card(index);
        true
    }
    pub(super) fn integration_answer(&mut self, card: Card) {
        let Some((_, Pick::Run(Op::Integration(id)))) = self.tools.choices.get(self.tools.selected)
        else {
            return;
        };
        if !self
            .room()
            .messages
            .iter()
            .filter_map(Row::wire)
            .any(|m| m.id == *id && m.author.id == card.id && m.integration == Some(card.kind))
        {
            self.tools.error = "Wiadomość jest już niedostępna.".into();
            return;
        }
        let mut rows = Vec::new();
        let w = self.geometry.w;
        let info = admin::bots::info;
        info(
            &mut rows,
            match card.kind {
                Integration::Bot => "Bot odpowiada na polecenia. Ich treść trafia do operatora.",
                Integration::Webhook => "Wiadomości publikuje zewnętrzna usługa.",
            },
            w,
        );
        if !card.active {
            info(&mut rows, "Integracja nieaktywna", w);
        }
        if card.kind == Integration::Bot {
            if let Some(slug) = card.slug {
                info(&mut rows, &format!("Katalog · {slug}"), w);
            }
            if let Some(op) = card.operator {
                info(&mut rows, &format!("Operator · {}", op.name), w);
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
