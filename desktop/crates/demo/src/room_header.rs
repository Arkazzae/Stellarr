//! The bar above a channel's transcript. It is painted on every frame.
use super::*;
use Control::*;
use stellarr_ui::icons::draw as icon;
use view::label;

impl ChatScene {
    pub(super) fn paint_header(&self, s: &mut Surface, list: &[(Control, Rect)]) {
        let g = &self.geometry;
        let v = g.viewport;
        let end = g.end();
        let compact = v.x == 0;
        let left = v.x + if compact { 48 } else { 20 };
        let name = if self.no_text() {
            web!("srv.audit.kind.server")
        } else {
            self.channel(self.active)
        };
        let right = list
            .iter()
            .filter(|(c, r)| {
                r.x >= v.x && matches!(c, Older | History | Search | Notifications | Roster)
            })
            .map(|(_, r)| r.x - 6)
            .min()
            .unwrap_or(end - 12);
        icon(
            s,
            if self.no_text() { "server" } else { "hash" },
            left,
            17,
            18,
            DIM,
        );
        label(s, left + 30, 15, right, name, 16, INK);
        let start = left + 42 + width(name, 16) as i32;
        if !compact
            && right - start > 60
            && let Some((topic, _)) = self.shell.channels.get(self.active)
            && !topic.is_empty()
        {
            s.fill(Rect::new(start, 17, 1, 18), LINE);
            label(s, start + 12, 17, right, topic, 13, DIM);
        }
        s.fill(
            Rect::new(v.x, 51, (self.header_end() - v.x) as u32, 1),
            LINE,
        );
        for &(c, r) in list {
            match c {
                Menu => self.button(s, c, r, "list"),
                History => self.button(s, c, r, "channelPanel"),
                Notifications => {
                    self.button(s, c, r, "bell");
                    if self.inbox_unread > 0 {
                        let text = self.inbox_unread.min(99).to_string();
                        let w = width(&text, 11) + 8;
                        let x = r.x + r.width as i32 - w as i32;
                        s.rounded(Rect::new(x, r.y, w, 15), 7, rgb(182, 38, 58));
                        draw(s, x + 4, r.y + 1, &text, 11, WHITE);
                    }
                }
                Search => self.button(s, c, r, "search"),
                Older => {
                    s.rounded(r, 6, OVER);
                    draw(
                        s,
                        r.x + 10,
                        r.y + 7,
                        tr!("Starsze", "Older", "Ältere"),
                        13,
                        BODY,
                    )
                }
                Roster if g.roster.width == 0 => self.button(s, c, r, "users"),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(w: u32, h: u32) -> ChatScene {
        let mut c = ChatScene::connected(
            w,
            h,
            "Klub Nocny".into(),
            "Ja".into(),
            vec!["ogólny-i-bardzo-długa-nazwa-kanału".into(), "wypady".into()],
        );
        c.shell.channels = vec![
            (
                "Sprawy klubowe, spotkania i wszystko, co trzeba wiedzieć przed wyjazdem".into(),
                String::new(),
            ),
            (String::new(), String::new()),
        ];
        c.inbox_unread = 120;
        c.live.as_mut().unwrap().older = true;
        c.relayout();
        c
    }

    #[test]
    #[ignore = "prints header painting cost; run with --ignored --nocapture"]
    fn header_paint_cost() {
        for (w, h) in [(320, 700), (680, 680), (1280, 800), (1440, 900)] {
            let c = scene(w, h);
            let list = c.controls();
            let mut s = Surface::new(w, h);
            let mut run = |n: u32| {
                let t = std::time::Instant::now();
                for _ in 0..n {
                    s.with_palette(c.appearance.colors, |s| c.paint_header(s, &list));
                }
                t.elapsed().as_nanos() as u64 / u64::from(n)
            };
            for _ in 0..20 {
                run(50);
            }
            let mut samples: Vec<u64> = (0..201).map(|_| run(50)).collect();
            samples.sort_unstable();
            let at = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1];
            println!(
                "header {w}x{h}: p50 {} ns, p95 {} ns, p99 {} ns",
                at(50),
                at(95),
                at(99)
            );
        }
    }
}
