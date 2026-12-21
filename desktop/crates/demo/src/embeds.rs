//! Server-built previews and native GIF cards. External links always go
//! through the native confirmation dialog.
use super::*;
use std::cell::Cell;
use stellarr_client::{
    chat_ops::{Embed, preview_destination},
    images,
};
use stellarr_ui::{icons::draw as icon, text::draw_author};

#[derive(Clone, Copy, Default)]
struct Layout {
    width: u32,
    height: u32,
    thumb: u32,
    stage: u32,
    text: u32,
}
pub(super) struct Card {
    pub(super) url: String,
    pub(super) gif: Option<String>,
    host: String,
    title: String,
    description: String,
    thumb: Option<String>,
    full: bool,
    video: bool,
    layout: Cell<Option<Layout>>,
}
fn clean(value: &str, max: usize) -> String {
    value
        .chars()
        .take(max)
        .map(|c| {
            if c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') {
                ' '
            } else {
                c
            }
        })
        .collect()
}
fn fit(s: &mut Surface, x: i32, y: i32, text: &str, limit: u32, color: Color, truncate: bool) {
    if !truncate && width(text, 12) <= limit {
        draw(s, x, y, text, 12, color);
        return;
    }
    let end = limit.saturating_sub(width("…", 12));
    let first = wrap(text, 12, end).next().unwrap_or("");
    draw(s, x, y, first, 12, color);
    draw(s, x + width(first, 12) as i32, y, "…", 12, color)
}
impl Card {
    pub(super) fn gif(url: &str, id: &str, name: &str) -> Self {
        Self {
            url: url.into(),
            gif: Some(id.into()),
            host: clean(name, 60),
            title: String::new(),
            description: String::new(),
            thumb: None,
            full: true,
            video: false,
            layout: Cell::default(),
        }
    }
    pub(super) fn new(e: &Embed) -> Option<Self> {
        let (url, host) = preview_destination(&e.url)?;
        let video = e.kind == "video" && e.provider_id.is_some();
        let thumb = e
            .thumbnail_url
            .as_ref()
            .filter(|s| images::valid(s))
            .cloned();
        if !video
            && e.title.is_none()
            && e.description.is_none()
            && thumb.is_none()
            && !e.animation_url.as_deref().is_some_and(images::valid)
        {
            return None;
        }
        let full = video
            || thumb.is_some()
                && (e.provider == "gif"
                    || matches!(host.as_str(), "TENOR.COM" | "KLIPY.COM")
                    || e.animation_url.is_some());
        Some(Self {
            gif: None,
            title: clean(e.title.as_deref().unwrap_or(&host), 256),
            description: clean(e.description.as_deref().unwrap_or(""), 512),
            url,
            host,
            thumb,
            video,
            full,
            layout: Cell::default(),
        })
    }
    fn layout(&self, column: u32) -> Layout {
        let width = column.min(420);
        if let Some(l) = self.layout.get().filter(|l| l.width == width) {
            return l;
        }
        let thumb = if self.full || self.thumb.is_none() {
            0
        } else if width < 380 {
            88
        } else {
            118
        };
        let stage = if self.full { width * 9 / 16 } else { 0 };
        let max = width.saturating_sub(thumb + 28);
        let lines = wrap(&self.title, 15, max).take(5).count() as u32;
        let summary = if self.description.is_empty() {
            0
        } else {
            3 + 18 * wrap(&self.description, 12, max).take(2).count() as u32
        };
        let text = 18 + 19 * lines + summary;
        let height = (24 + text + stage).max(if thumb > 0 { thumb.min(104) + 2 } else { 0 });
        let l = Layout {
            height,
            width,
            text,
            thumb,
            stage,
        };
        self.layout.set(Some(l));
        l
    }
    fn paint(&self, c: &ChatScene, s: &mut Surface, key: Option<Control>, r: Rect) {
        let l = self.layout(r.width);
        let active = key.is_some() && (c.focus.hovered == key || c.focus.focused == key);
        s.rounded(r, 10, if active { OVER } else { PANEL });
        let art = if l.stage > 0 {
            Rect::new(r.x + 1, r.y + 1, r.width.saturating_sub(2), l.stage)
        } else {
            Rect::new(r.x + 1, r.y + 1, l.thumb, r.height.saturating_sub(2))
        };
        if art.width > 0 && art.height > 0 {
            s.fill(art, CANVAS);
            if let Some(id) = &self.gif {
                c.draw_gif_card(s, id, art)
            }
            if let Some(path) = &self.thumb {
                c.draw_preview_image(s, path, art, self.full);
            }
            if self.video {
                let x = art.x + art.width as i32 / 2 - 18;
                let y = art.y + art.height as i32 / 2 - 18;
                s.rounded(Rect::new(x, y, 36, 36), 18, BRAND);
                icon(s, "link", x + 9, y + 9, 18, ON_BRAND);
            }
        }
        let x = r.x + 14 + l.thumb as i32;
        let max = r.width.saturating_sub(28 + l.thumb);
        let mut y = r.y + (l.stage + (r.height - l.stage - l.text) / 2) as i32;
        s.with_clip(Rect::new(x, y, max, l.text), |s| {
            fit(s, x, y, &self.host, max, DIM, false);
            y += 18;
            for line in wrap(&self.title, 15, max).take(5) {
                draw_author(s, x, y, line, if active { LILAC } else { INK });
                y += 19;
            }
            if !self.description.is_empty() {
                y += 3;
                let mut lines = wrap(&self.description, 12, max);
                if let Some(line) = lines.next() {
                    draw(s, x, y, line, 12, BODY)
                }
                if let Some(line) = lines.next() {
                    fit(s, x, y + 18, line, max, BODY, lines.next().is_some())
                }
            }
        });
        s.border(r, 10, 1, if active { LILAC } else { LINE });
    }
}
impl Row {
    pub(super) fn cards(&self) -> &[Card] {
        self.rich.as_ref().map_or(&[], |r| r.cards.as_slice())
    }
    pub(super) fn preview_height(&self, column: u32) -> u32 {
        self.cards()
            .iter()
            .map(|c| 6 + c.layout(column).height)
            .sum()
    }
}
impl ChatScene {
    pub(super) fn preview_rects(&self, i: usize) -> impl Iterator<Item = (Control, Rect)> + '_ {
        let row = &self.room().messages[i];
        let g = &self.geometry;
        let w = g.column();
        let x = g.viewport.x + g.padding() + 52;
        let mut y = if row.cards().is_empty() {
            0
        } else {
            let m = row.wire().unwrap();
            self.row_y(i) + self.room().timeline.height(i) as i32
                - self.appearance.style.pad as i32
                - row.extra_height(w) as i32
                + m.poll
                    .as_ref()
                    .map_or(0, |p| chat_ops::cards::poll_height(p) as i32)
        };
        row.cards().iter().enumerate().map(move |(n, c)| {
            let l = c.layout(w);
            let r = Rect::new(x, y + 6, l.width, l.height);
            y += l.height as i32 + 6;
            (Control::Preview(i, n), r)
        })
    }
    pub(super) fn draw_previews(
        &self,
        s: &mut Surface,
        row: &Row,
        channel_index: Option<usize>,
        area: Rect,
    ) -> u32 {
        let mut dy = 0;
        for (n, (card, r)) in row.card_rects(area).enumerate() {
            if channel_index.is_none() || r.intersection(self.geometry.viewport).is_some() {
                card.paint(self, s, channel_index.map(|i| Control::Preview(i, n)), r)
            }
            dy += r.height + 6;
        }
        dy
    }
}
impl Row {
    pub(super) fn card_rects(&self, area: Rect) -> impl Iterator<Item = (&Card, Rect)> {
        let mut y = area.y;
        self.cards().iter().map(move |card| {
            let l = card.layout(area.width);
            let r = Rect::new(area.x, y + 6, l.width, l.height);
            y += l.height as i32 + 6;
            (card, r)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, sync::Arc};
    use stellarr_client::Message as Wire;

    fn row(i: usize) -> Arc<Wire> {
        let mut m = Wire {
            id: format!("m{i}"),
            channel_id: "a".into(),
            content: "Kto idzie dziś na nocny spacer?".into(),
            created_at: format!("2026-12-19 18:{:02}", 40 + i % 20),
            ..Default::default()
        };
        m.author.id = format!("00000000-0000-4000-8000-{:012}", i + 1);
        m.author.display_name = ["Ada Nowak", "Emil Polak", "Mira Lis"][i % 3].into();
        Arc::new(m)
    }
    fn card() -> Embed {
        Embed {
            url: "https://mapy.example/noc".into(),
            domain: "incorrect.example".into(),
            title: Some("Nocna wyprawa do obserwatorium".into()),
            description: Some(
                "Spokojna trasa przez las. Początek przy zachodniej bramie, długość 12 km.".into(),
            ),
            thumbnail_url: Some("/assets/thumbnail".into()),
            ..Embed::default()
        }
    }
    fn sync(c: &mut ChatScene, rows: &[Arc<Wire>]) {
        c.snapshot(
            0,
            rows.iter().enumerate().map(|(i, m)| Message {
                raw: Some(m),
                id: &m.id,
                name: &m.author.display_name,
                author_id: &m.author.id,
                created_at: &m.created_at,
                own: i == 0,
                edited: false,
                likes: 0,
                liked: false,
                reply: None,
                content: &m.content,
            }),
            false,
        )
    }
    fn scene(w: u32, h: u32) -> ChatScene {
        ChatScene::connected(
            w,
            h,
            "Klub Nocny".into(),
            "Ada Nowak".into(),
            ["ogólny", "nocne-wypady", "fotografia", "giełda-sprzętu"]
                .map(String::from)
                .to_vec(),
        )
    }
    fn linked(i: usize) -> Arc<Wire> {
        let mut r = row(i);
        let m = Arc::make_mut(&mut r);
        m.content = card().url;
        m.embeds.push(card());
        r
    }
    #[test]
    fn growth_and_clearing_keep_the_visible_anchor_and_content() {
        for w in [320, 680, 1280] {
            let mut c = scene(w, 640);
            let mut rows = (0..60).map(row).collect::<Vec<_>>();
            rows[1] = linked(1);
            let m = Arc::make_mut(&mut rows[1]);
            m.embeds.clear();
            sync(&mut c, &rows);
            c.scroll_by(-300);
            let i = c.room().timeline.visible().start;
            let y = c.row_y(i);
            let height = c.room().timeline.height(1);
            rows[1] = linked(1);
            sync(&mut c, &rows);
            assert_eq!(y, c.row_y(i));
            assert!(c.room().timeline.height(1) > height);
            let m = &c.room().messages[1];
            assert_eq!(m.body, card().url);
            assert_eq!(m.body_height(c.geometry.column(), c.appearance.style), 0);
            assert_eq!(m.cards()[0].host, "MAPY.EXAMPLE");
            Arc::make_mut(&mut rows[1]).embeds.clear();
            sync(&mut c, &rows);
            assert_eq!(height, c.room().timeline.height(1));
            assert_eq!(y, c.row_y(i));
            c.scroll_by(i64::MAX);
            rows[59] = linked(59);
            sync(&mut c, &rows);
            assert_eq!(
                c.room().timeline.row_y(60),
                c.geometry.viewport.height as i64
            )
        }
    }
    #[test]
    fn activating_a_card_requires_confirmation_and_a_live_target() {
        let mut c = scene(320, 680);
        let mut rows = [linked(0)];
        sync(&mut c, &rows);
        let (key, r) = c.preview_rects(0).next().unwrap();
        assert_eq!(r.intersection(c.geometry.viewport), Some(r));
        c.event(Event::Move(r.x + 5, r.y + 5), 0);
        assert_eq!(c.focus.hovered, Some(key));
        c.event(Event::Down, 0);
        Arc::make_mut(&mut rows[0]).embeds.clear();
        sync(&mut c, &rows);
        c.event(Event::Up, 0);
        assert!(!c.tools.is_open());
        sync(&mut c, &[linked(0)]);
        assert_eq!(c.next(None, true), Some(key));
        c.focus.focused = Some(key);
        c.event(Event::Key(Key::Enter), 0);
        assert!(c.tools.is_open());
        assert!(c.take_action().is_none());
    }
    #[test]
    fn compact_actions_and_preview_have_separate_targets_and_stable_ids() {
        for w in [320, 680, 767, 768, 1280] {
            let mut c = scene(w, 700);
            let mut rows = vec![linked(1)];
            sync(&mut c, &rows);
            let more = c.more_rect(0);
            assert_eq!(more.is_some(), w < 768);
            if let Some(r) = more {
                let link = c.preview_rects(0).next().unwrap().1;
                assert!(r.intersection(link).is_none());
                assert_eq!(r.width, 44);
                assert!(c.channel_touch(r.x + 22, r.y + 22, true));
                c.event(Event::Down, 0);
                c.event(Event::Up, 0);
                assert!(c.tools.is_open());
                rows.insert(0, row(0));
                sync(&mut c, &rows);
                let reply = c
                    .choice_labels()
                    .iter()
                    .position(|l| *l == web!("message.action.reply"))
                    .unwrap();
                for _ in 0..reply {
                    c.event(Event::Key(Key::Down), 0);
                }
                c.event(Event::Key(Key::Enter), 0);
                assert!(matches!(c.room().mode,Some(Mode::Reply(ref id,_)) if id=="m1"));
            }
            c.pointer_coarse(true);
            assert!(c.compact_composer(&c.geometry));
            assert_eq!(c.more_rect(0).is_some(), w < 768);
            c.pointer_coarse(false);
            assert_eq!(c.compact_composer(&c.geometry), w < 768);
        }
    }
    #[test]
    fn unsafe_thumbnails_links_and_spoilers_are_not_disclosed() {
        let mut e = card();
        e.thumbnail_url = Some("https://remote.test/pixel".into());
        assert!(Card::new(&e).unwrap().thumb.is_none());
        e.url = "javascript:alert(0)".into();
        assert!(Card::new(&e).is_none());
        let mut r = linked(0);
        Arc::make_mut(&mut r).content = format!("||{}||", card().url);
        let mut c = scene(320, 680);
        sync(&mut c, &[r]);
        assert!(c.room().messages[0].cards().is_empty())
    }
    #[test]
    #[ignore = "writes paired synthetic channel previews under STELLARR_PREVIEW_DIR"]
    fn preview_embeds() {
        let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
        for (w, h) in [(320, 700), (680, 680), (1280, 800)] {
            let mut c = scene(w, h);
            c.channels(vec![(String::new(), "Tekstowe".into()); 4]);
            let users = [
                "Ada Nowak",
                "Emil Polak",
                "Mira Lis",
                "Norbert Rak",
                "Stefan Król",
                "Zofia Kot",
            ]
            .iter()
            .enumerate()
            .map(|(i, name)| stellarr_client::Member {
                id: row(i).author.id.clone(),
                username: ["ada", "emil", "mira", "norbert", "stefan", "zofia"][i].into(),
                display_name: name.to_string(),
                presence: ["online", "idle", "dnd", "online", "offline", "offline"][i].into(),
                ..Default::default()
            })
            .collect::<Vec<_>>();
            c.me_id(users[0].id.clone());
            c.roster_members(&users);
            c.status("Połączono");
            let mut v = stellarr_client::voice::fixture();
            v.members.clear();
            c.voice = Some(v);
            c.resize(w, h);
            let mut rows = [row(0), linked(1), linked(2)];
            Arc::make_mut(&mut rows[1])
                .content
                .insert_str(0, "Tak, tu jest trasa: ");
            let b = Arc::make_mut(&mut rows[2]);
            b.content = "https://klub.example/zapisy".into();
            b.embeds = vec![Embed {
                url: b.content.clone(),
                domain: "klub.example".into(),
                title: Some("Zapisy na sobotę".into()),
                description: Some("Zabierz latarkę i ciepłą herbatę.".into()),
                ..Embed::default()
            }];
            let mut rgba = Vec::new();
            for y in 0..168_i32 {
                for x in 0..280_i32 {
                    let mut color = [18 + y / 2, 20 + y / 3, 62 + y / 2];
                    if (x * 29 + y * 17 + x * y * 3) % 397 == 1 {
                        color = [238, 228, 240]
                    }
                    if (x - 187).pow(2) + (y - 55).pow(2) < 324 {
                        color = [255, 225, 172]
                    }
                    if y > 97 + (x - 63).abs() * 3 / 10 || y > 80 + (x - 221).abs() * 4 / 10 {
                        color = [63, 50, 91]
                    }
                    if y > 112 + (x - 132).abs() * 2 / 10 {
                        color = [38, 36, 70]
                    }
                    if y > 119 + x / 7 || y > 124 + (280 - x) / 4 {
                        color = [21, 23, 48]
                    }
                    rgba.extend(color.map(|n| n as u8));
                    rgba.push(255)
                }
            }
            c.image("/assets/thumbnail".into(), 280, 168, rgba.clone());
            sync(&mut c, &rows);
            let name = if std::env::var_os("STELLARR_GIF_PREVIEW").is_some() {
                c.fixture_gifs(rgba);
                "gifs"
            } else {
                "embeds"
            };
            let mut s = Surface::new(w, h);
            c.draw(&mut s);
            let mut file = std::io::BufWriter::new(
                std::fs::File::create(dir.join(format!("{name}-native-{w}.ppm"))).unwrap(),
            );
            write!(file, "P6\n{w} {h}\n255\n").unwrap();
            for p in s.pixels().as_chunks::<4>().0 {
                file.write_all(&p[..3]).unwrap()
            }
        }
    }
}
