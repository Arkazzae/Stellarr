//! The page is the receive allowlist. Only the focused share may carry sound.
use super::*;

pub const PAGE: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tile {
    pub user: String,
    pub screen: bool,
}

#[derive(Default, Debug)]
pub(super) struct Stage {
    me: String,
    pub hidden: bool,
    pub focus: Option<Tile>,
    pub page: usize,
    pictures: Vec<(Track, Vec<u8>)>,
    pub speakers: Vec<String>,
}

impl Controller {
    pub fn open_stage(&mut self, me: &str) {
        self.stage.me = me.to_owned();
        self.monitor(true);
    }
    pub fn stage_hidden(&mut self, hidden: bool) {
        if self.routes.monitor && hidden != self.stage.hidden {
            self.stage.hidden = hidden;
            if hidden {
                self.preview = None;
                self.routes.listen = false;
            }
            self.send_stage()
        }
    }
    pub fn focused(&self) -> Option<&Tile> {
        self.stage.focus.as_ref()
    }
    pub fn speaking(&self, user: &str) -> bool {
        !self.deaf
            && self.stage.speakers.iter().any(|id| {
                if user == self.stage.me {
                    id.is_empty() && !self.muted
                } else {
                    id == user
                }
            })
    }
    pub fn participants(&self) -> &[Member] {
        self.current
            .and_then(|i| self.members.get(&self.rooms[i].id))
            .map_or(&[], Vec::as_slice)
    }
    pub(super) fn tiles(&self) -> Vec<Tile> {
        let mut tiles = vec![];
        if self.sharing() {
            tiles.push(Tile {
                user: self.stage.me.clone(),
                screen: true,
            });
        }
        for t in self.sources.iter().filter(|t| t.source == Source::Screen) {
            tiles.push(Tile {
                user: t.user.clone(),
                screen: true,
            });
        }
        tiles.push(Tile {
            user: self.stage.me.clone(),
            screen: false,
        });
        for m in self
            .participants()
            .iter()
            .filter(|m| m.user_id != self.stage.me)
        {
            tiles.push(Tile {
                user: m.user_id.clone(),
                screen: false,
            });
        }
        tiles
    }
    pub fn page(&self) -> (usize, usize) {
        let size = if self.focused().is_some() {
            PAGE - 1
        } else {
            PAGE
        };
        let pages = (self.tiles().len() - usize::from(self.focused().is_some()))
            .div_ceil(size)
            .max(1);
        (self.stage.page.min(pages - 1), pages)
    }
    pub fn visible(&self) -> Vec<Tile> {
        let mut tiles = self.tiles();
        let size = PAGE - usize::from(self.focused().is_some());
        tiles.retain(|t| Some(t) != self.focused());
        self.focused()
            .cloned()
            .into_iter()
            .chain(tiles.into_iter().skip(self.page().0 * size).take(size))
            .collect()
    }
    pub fn advance(&mut self) {
        let (page, count) = self.page();
        self.stage.page = (page + 1) % count;
        self.send_stage()
    }
    pub fn track(&self, tile: &Tile) -> Option<&Track> {
        self.sources
            .iter()
            .find(|t| t.user == tile.user && (t.source == Source::Screen) == tile.screen)
    }
    pub fn focus_tile(&mut self, index: Option<usize>) {
        let choice = index
            .and_then(|i| self.visible().get(i).cloned())
            .filter(|t| Some(t) != self.focused());
        self.watching = choice.as_ref().and_then(|t| self.track(t)).cloned();
        self.stage.focus = choice;
        self.stage.page = 0;
        self.routes.listen = false;
        self.send_stage();
    }
    pub(super) fn wanted(&self) -> Vec<Track> {
        if !self.routes.monitor || self.stage.hidden {
            return vec![];
        }
        self.visible()
            .iter()
            .filter(|tile| !tile.screen || Some(*tile) == self.focused())
            .filter_map(|t| self.track(t).cloned())
            .collect()
    }
    pub(super) fn send_stage(&mut self) {
        if self.focused().is_some_and(|t| !self.tiles().contains(t)) {
            self.stage.focus = None;
            self.routes.listen = false;
        }
        self.watching = self.focused().and_then(|t| self.track(t)).cloned();
        self.stage.page = self.page().0;
        let wanted = self.wanted();
        self.stage.pictures.retain(|(t, _)| wanted.contains(t));
        self.send()
    }
    pub fn frame(&self, tile: &Tile) -> Option<&[u8]> {
        if tile.user == self.stage.me && !tile.screen {
            return self.preview.as_deref();
        }
        let track = self.track(tile)?;
        self.stage
            .pictures
            .iter()
            .find(|(t, _)| t == track)
            .map(|(_, p)| p.as_slice())
    }
    pub(super) fn picture(&mut self, t: Track, p: Vec<u8>) {
        if !self.wanted().contains(&t) {
            return;
        }
        self.stage.pictures.retain(|(old, _)| old != &t);
        if p.len() == 960 * 540 * 4 {
            self.stage.pictures.push((t, p))
        }
    }
}

#[test]
fn page_focus_and_leave_revoke_video_and_share_audio() {
    let (mut c, rx) = fresh_controller(
        vec![Channel {
            id: "room".into(),
            name: "R".into(),
        }],
        HashMap::new(),
    );
    c.select(Some(0));
    c.update(Update::Connected(1));
    let members = (0..10)
        .map(|i| Member {
            user_id: i.to_string(),
            display_name: "Test".into(),
            muted: true,
        })
        .collect();
    c.update(Update::Roster(Roster {
        channel_id: "room".into(),
        sequence: 1,
        participants: members,
    }));
    let mut tracks: Vec<_> = (1..10)
        .map(|i| Track {
            user: i.to_string(),
            mid: i.to_string(),
            stream: "camera".into(),
            source: Source::Camera,
        })
        .collect();
    tracks.push(Track {
        user: "1".into(),
        mid: "s".into(),
        stream: "screen".into(),
        source: Source::Screen,
    });
    c.update(Update::Sources(1, tracks.clone()));
    assert!(c.wanted().is_empty());
    c.open_stage("0");
    assert_eq!(c.wanted(), tracks[..4]);
    c.focus_tile(Some(0));
    c.toggle_screen_sound();
    assert!(c.listening());
    assert_eq!(c.wanted()[0], tracks[9]);
    c.advance();
    assert_eq!(c.wanted().len(), PAGE);
    c.picture(tracks[0].clone(), vec![1; 960 * 540 * 4]);
    assert!(c.stage.pictures.is_empty());
    tracks.pop();
    c.update(Update::Sources(1, tracks));
    assert!(!c.listening() && c.focused().is_none());
    c.capture(Some(Source::Screen));
    c.preview_camera();
    let share = rx.borrow().as_ref().unwrap().sharing.clone().unwrap();
    c.monitor(false);
    assert!(!c.camera() && !share.revoked() && rx.borrow().as_ref().unwrap().wanted.is_empty());
    c.capture(Some(Source::Camera));
    let cam = rx.borrow().as_ref().unwrap().capture.clone().unwrap();
    c.stop(Source::Screen);
    assert!(share.revoked() && !cam.revoked());
    c.select(None);
    assert!(cam.revoked());
}

#[cfg(feature = "fixtures")]
impl Controller {
    pub fn fixture_tracks(&mut self) {
        let tracks = self
            .participants()
            .iter()
            .take(2)
            .enumerate()
            .map(|(i, m)| Track {
                user: m.user_id.clone(),
                stream: i.to_string(),
                mid: i.to_string(),
                source: if i == 0 {
                    Source::Screen
                } else {
                    Source::Camera
                },
            })
            .collect();
        self.update(Update::Sources(self.generation, tracks));
    }
    /// Seat `people` synthetic members in the joined room. The first
    /// `cameras` publish a camera and the first person also shares a screen.
    pub fn fixture_crowd(&mut self, people: usize, cameras: usize) {
        let Some(i) = self.current else { return };
        let members: Vec<_> = (0..people)
            .map(|n| Member {
                user_id: format!("Osoba {n}"),
                display_name: format!("Osoba {}", n + 1),
                muted: n % 3 == 2,
            })
            .collect();
        let mut tracks: Vec<_> = members
            .iter()
            .take(cameras)
            .enumerate()
            .map(|(n, m)| Track {
                user: m.user_id.clone(),
                stream: "camera".into(),
                mid: format!("c{n}"),
                source: Source::Camera,
            })
            .collect();
        if let Some(m) = members.first() {
            tracks.push(Track {
                user: m.user_id.clone(),
                stream: "screen".into(),
                mid: "s".into(),
                source: Source::Screen,
            })
        }
        self.members.insert(self.rooms[i].id.clone(), members);
        self.update(Update::Sources(self.generation, tracks));
    }
}
