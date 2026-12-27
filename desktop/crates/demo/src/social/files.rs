//! The files of a private message, each on its way from the moment it is
//! added, as the web's attachment queue sends them: its chip over the field
//! says how that goes, and the message leaves once every file is on the
//! server. The draft holds the files. How far each is stands here, by the id
//! it waits under, also while another conversation is open.
use super::*;
use crate::composer::chips::{Chip, Part, Queue, State as Way, Strip, lay, most};
use std::collections::HashMap;
use stellarr_client::social::{MAX_ATTACHMENTS, Upload};

#[derive(Default)]
pub(super) struct Uploads {
    how: HashMap<String, Upload>,
    /// Files to send and to take out again, apart from the panel's one
    /// request.
    outbox: Vec<Op>,
}

impl Panel {
    /// The files over the field, in their order. One kept from an earlier
    /// run goes up once the person says so, as on the web.
    pub(crate) fn chips(&self) -> Vec<Chip> {
        let chip = |file: &Waiting| {
            let how = self.uploads.how.get(&file.id);
            let way = how.map_or(Way::Restored, |how| match *how {
                Upload::Going { sent, total } => Way::Uploading { sent, total },
                Upload::Ready(_) => Way::Ready(String::new()),
                Upload::Failed => Way::Refused,
            });
            Chip::new(0, file.clone(), way)
        };
        self.files.iter().map(chip).collect()
    }
    /// Whether a file of any conversation is on its way to the server.
    pub(crate) fn uploading(&self) -> bool {
        let going = |how: &Upload| matches!(how, Upload::Going { .. });
        self.uploads.how.values().any(going)
    }
    /// Whether every file is on the server: web `attachmentsBlocked`.
    pub(super) fn files_up(&self) -> bool {
        let up = |file: &Waiting| matches!(self.uploads.how.get(&file.id), Some(Upload::Ready(_)));
        self.files.iter().all(up)
    }
    /// Adds a file to the open conversation's message and sends it up.
    pub(crate) fn add_file(&mut self, source: Source) {
        if self.files.len() >= MAX_ATTACHMENTS {
            self.unsent = web!("composer.attachmentLimit");
            return;
        }
        self.draft_changed();
        self.files.push(source.into());
        self.send_up(self.files.len() - 1);
    }
    /// Sends the `n`th file for the first time, or again.
    fn send_up(&mut self, n: usize) {
        if let Some(file) = self.files.get(n) {
            let total = file.source.size();
            let how = Upload::Going { sent: 0, total };
            self.uploads.how.insert(file.id.clone(), how);
            self.ask_up(n);
        }
    }
    /// Asks for the `n`th file on the server in the form the conversation
    /// takes now: sealed on this device before it leaves, or as it is.
    fn ask_up(&mut self, n: usize) {
        if let (Some(file), Some(c)) = (self.files.get(n), self.current()) {
            let op = Op::Attach {
                conversation: c.id.clone(),
                peer: c.peer.id.clone(),
                file: file.clone(),
                sealed: self.unlocked,
            };
            self.uploads.outbox.push(op);
        }
    }
    /// The draft is back in its field. Its files may have been stopped since,
    /// or be on the server in the form the conversation had before: the
    /// client sends what is missing and says so of the rest.
    pub(super) fn files_return(&mut self) {
        for n in 0..self.files.len() {
            let how = self.uploads.how.get(&self.files[n].id);
            if matches!(how, Some(Upload::Going { .. } | Upload::Ready(_))) {
                self.ask_up(n);
            }
        }
    }
    /// Takes the `n`th file out of the message. Its upload stops, and what
    /// would open it on the server goes.
    fn drop_file(&mut self, n: usize) {
        if n < self.files.len() {
            let id = self.files.remove(n).id;
            self.uploads.how.remove(&id);
            self.uploads.outbox.push(Op::Detach(id));
            self.draft_changed();
        }
    }
    /// Moves the file at `from` to `to`, as the web's `moveChip` does.
    pub(crate) fn reorder_file(&mut self, from: usize, to: usize) -> bool {
        if from == to || from.max(to) >= self.files.len() {
            return false;
        }
        let file = self.files.remove(from);
        self.files.insert(to, file);
        self.retry = None;
        true
    }
    /// These files went out with their message.
    pub(super) fn files_sent(&mut self, ids: &[String]) {
        for id in ids {
            self.uploads.how.remove(id);
        }
    }
    /// The client's word on the file waiting under `id`. One taken out since
    /// has nothing to change.
    pub(super) fn file_told(&mut self, id: &str, told: Upload) {
        if let Some(how) = self.uploads.how.get_mut(id) {
            *how = told;
        }
        if self.unsent == web!("composer.waitForAttachments") && self.files_up() {
            self.unsent = "";
        }
    }
}

impl ChatScene {
    /// The requests to send files up and take them out, for the app to send
    /// now.
    pub fn take_private_uploads(&mut self) -> Vec<Op> {
        std::mem::take(&mut self.social.uploads.outbox)
    }
    /// Whether the open conversation's message takes a file now, also while
    /// the one before it is on its way.
    pub(crate) fn takes_files(&self) -> bool {
        let p = &self.social;
        self.dm_composing()
            && p.takes_words()
            && !self.floating()
            && !p.home.drawer
            && !p.home.find
            && p.current().is_some_and(|c| p.can_call(c))
    }
    /// The files' strip over `row` and over the bar that stands on it.
    pub(super) fn dm_strip(&self, row: &field::Row) -> Strip {
        let g = &self.geometry;
        let f = row.base();
        let bottom = f.y - self.dm_waiting_reserve();
        let touch = self.compact_composer(g);
        let limit = most(bottom, room::HEAD);
        lay(&self.social.chips(), f.x, bottom, f.width, limit, touch)
    }
    /// The same strip while the pointer can lift a chip in it: nothing lies
    /// over it where no control has the pointer.
    pub(crate) fn dm_strip_in_reach(&self) -> Option<Strip> {
        let free = self.takes_files() && self.social.hover.is_none() && !self.talk_covered();
        free.then(|| {
            let area = self.social_area();
            self.dm_strip(&self.dm_row(area.x, area.width))
        })
    }
    /// The chips' buttons, in the web's order.
    pub(super) fn dm_chip_controls(
        &self,
        row: &field::Row,
        controls: &mut Vec<(Button, Rect, &'static str)>,
    ) {
        for placed in self.dm_strip(row).chips {
            if let Some(r) = placed.retry {
                controls.push((Button::Chip(placed.n, Part::Retry), r, "refresh"));
            }
            controls.push((Button::Chip(placed.n, Part::Remove), placed.remove, "x"));
        }
    }
    pub(super) fn paint_dm_strip(&self, s: &mut Surface, row: &field::Row) {
        let p = &self.social;
        self.paint_strip(s, &self.dm_strip(row), Queue::Direct, |n, part, _| {
            let b = Some(Button::Chip(n, part));
            (p.hover == b, p.home.focus == b)
        });
    }
    /// A chip's button. The keyboard goes from there to the chip's next
    /// button, a neighbour's, or the field once none is left.
    pub(super) fn press_dm_chip(&mut self, n: usize, part: Part) {
        let p = &mut self.social;
        match part {
            Part::Retry => p.send_up(n),
            Part::Remove => p.drop_file(n),
        }
        p.hover = None;
        if p.home.focus.is_some() {
            let next = match p.files.len() {
                0 => Button::Input,
                left => Button::Chip(n.min(left - 1), Part::Remove),
            };
            self.focus_on(next);
        }
    }
    /// A chip carried to another place in its strip, ahead of the controls
    /// under the pointer. True when the event is spent.
    pub(super) fn carry_dm_chip(&mut self, e: &Event) -> bool {
        let lifts = || matches!(e, Event::Down) && self.dm_strip_in_reach().is_some();
        if !self.chips.carrying(Queue::Direct) && !lifts() {
            return false;
        }
        let area = self.social_area();
        let strip = self.dm_strip(&self.dm_row(area.x, area.width));
        let spent = self.carry_chip(e, &strip, Queue::Direct, self.pointer);
        if spent {
            if let Event::Move(x, y) = e {
                self.pointer = Some((*x, *y));
            }
            self.social.hover = None;
            self.social.pressed = None;
        }
        spent
    }
}

/// Puts every file asked for on the server, as the client would say it, and
/// gives what was asked.
#[cfg(test)]
pub(super) fn all_up(scene: &mut ChatScene) -> Vec<Op> {
    let asked = scene.take_private_uploads();
    for op in &asked {
        if let Op::Attach { file, .. } = op {
            scene.social_result(View::Upload(file.id.clone(), Upload::Ready(7)));
        }
    }
    asked
}

#[cfg(test)]
mod tests {
    use super::super::composer::{dm_plain, dm_press};
    use super::super::tests::{chat, page, state};
    use super::*;
    use crate::accessibility::{Snapshot, Target, live::Line};

    fn drop_in(scene: &mut ChatScene, name: &str) {
        scene.event(Event::Drop(name.into()), 0);
    }
    /// The files asked for since the last look: name, peer and form.
    fn asked(ops: &[Op]) -> Vec<(String, &str, bool)> {
        let one = |op| match op {
            &Op::Attach {
                ref conversation,
                ref peer,
                ref file,
                sealed,
            } => {
                assert_eq!(conversation, "dm");
                (file.source.name(), peer.as_str(), sealed)
            }
            other => panic!("{other:?}"),
        };
        ops.iter().map(one).collect()
    }
    fn ids(scene: &ChatScene) -> Vec<String> {
        let files = scene.social.files.iter();
        files.map(|f| f.id.clone()).collect()
    }
    fn told(scene: &mut ChatScene, id: &str, how: Upload) {
        scene.social_result(View::Upload(id.into(), how));
    }

    #[test]
    fn a_movie_held_over_a_conversation_has_a_drop_target_even_after_a_photo() {
        let mut scene = dm_plain(1280, 800);
        assert!(scene.drop_hover(true));
        drop_in(&mut scene, "photo.png");
        scene.event(Event::Blur, 0);
        assert!(scene.drop_hover(true));
        drop_in(&mut scene, "movie.mp4");
        let jobs = scene.take_private_uploads();
        assert_eq!(
            asked(&jobs),
            [
                ("photo.png".into(), "maja", false),
                ("movie.mp4".into(), "maja", false)
            ]
        );
    }

    #[test]
    fn a_file_goes_up_as_it_is_added_and_the_message_waits_for_it() {
        let mut scene = dm_plain(1280, 800);
        for name in ["a.png", "b.txt"] {
            drop_in(&mut scene, name);
        }
        let ops = scene.take_private_uploads();
        let plain = |name: &str| (name.to_owned(), "maja", false);
        assert_eq!(asked(&ops), [plain("a.png"), plain("b.txt")]);
        // Nothing is asked twice, and nothing of it holds the field up.
        assert!(scene.take_private_uploads().is_empty() && scene.take_action().is_none());
        scene.event(Event::Text("oba".into()), 0);
        let files = ids(&scene);
        told(&mut scene, &files[0], Upload::Ready(5));
        let going = Upload::Going { sent: 3, total: 9 };
        told(&mut scene, &files[1], going);
        assert_eq!(scene.social.chips()[1].progress(), Some(3. / 9.));
        scene.event(Event::Key(Key::Enter), 0);
        assert!(scene.take_action().is_none() && !scene.social.pending);
        assert_eq!(scene.social.unsent, web!("composer.waitForAttachments"));
        told(&mut scene, &files[1], Upload::Ready(9));
        assert_eq!(scene.social.notice, "");
        scene.event(Event::Key(Key::Enter), 0);
        let Some(Action::Social(Op::SendFile { files: sent, .. })) = scene.take_action() else {
            panic!("no send")
        };
        assert_eq!(sent, scene.social.files);
        // The next message's file goes up while this one is on its way, and
        // stays when it has arrived.
        drop_in(&mut scene, "c.png");
        assert_eq!(asked(&all_up(&mut scene)), [plain("c.png")]);
        let mut message = page(false).messages.remove(0);
        message.channel_id = "dm".into();
        scene.social_result(View::Sent(message));
        assert_eq!(scene.social.file_names(), ["c.png"]);
        assert!(scene.social.files_up() && scene.social.uploads.how.len() == 1);
    }

    #[test]
    fn a_refused_file_is_tried_again_and_a_removed_one_is_taken_back() {
        let mut scene = dm_plain(1280, 800);
        for name in ["a.png", "b.txt"] {
            drop_in(&mut scene, name);
        }
        scene.take_private_uploads();
        let files = ids(&scene);
        told(&mut scene, &files[0], Upload::Ready(5));
        told(&mut scene, &files[1], Upload::Failed);
        assert_eq!(
            scene.social.chips()[1].status(),
            web!("attachment.uploadFailed")
        );
        let tree = Snapshot::new(1., None, Some(&scene));
        let said = |line| {
            let item = tree
                .items
                .iter()
                .find(|i| *i.target() == Target::Live(line));
            item.map(|i| i.node.label().unwrap_or_default().to_owned())
        };
        assert!(said(Line::NotUploaded).is_some_and(|words| words.starts_with("b.txt")));
        assert_eq!(said(Line::Uploading), None);
        dm_press(&mut scene, Button::Chip(1, Part::Retry));
        let again = scene.take_private_uploads();
        assert!(matches!(&again[..], [Op::Attach { file, .. }] if file.id == files[1]));
        // Taken out: the client drops it, whatever it still says.
        for n in [1, 0] {
            dm_press(&mut scene, Button::Chip(n, Part::Remove));
            assert_eq!(scene.take_private_uploads(), [Op::Detach(files[n].clone())]);
            told(&mut scene, &files[n], Upload::Ready(9));
        }
        assert!(scene.social.files.is_empty() && scene.social.uploads.how.is_empty());
        assert!(scene.social.chips().is_empty());
    }

    /// A file of an encrypted conversation is only ever asked for sealed,
    /// also one that was up before the conversation was.
    #[test]
    fn a_locked_or_newly_encrypted_conversation_asks_for_its_files_again() {
        let mut scene = dm_plain(1280, 800);
        drop_in(&mut scene, "a.png");
        assert_eq!(
            asked(&all_up(&mut scene)),
            [("a.png".into(), "maja", false)]
        );
        let on = state().conversations.remove(0).encryption;
        scene.social_result(View::Changed("dm".into(), on));
        assert!(scene.social.files.is_empty());
        assert!(scene.take_private_uploads().is_empty());
        let sealed = [("a.png".to_owned(), "maja", true)];
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert_eq!(asked(&scene.take_private_uploads()), sealed);
        // Sent again in the new form, it holds the message up like any other.
        let id = ids(&scene).remove(0);
        told(&mut scene, &id, Upload::Going { sent: 1, total: 9 });
        assert!(!scene.social.files_up());
        // A lock stops it and it is asked for once the keys are back.
        scene.social_result(View::AccountChanged);
        assert!(scene.take_private_uploads().is_empty());
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert_eq!(asked(&all_up(&mut scene)), sealed);
        assert!(scene.social.files_up());
        // One that failed waits for the person.
        told(&mut scene, &id, Upload::Failed);
        scene.social_result(View::AccountChanged);
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert!(scene.take_private_uploads().is_empty());
    }

    #[test]
    fn a_kept_file_goes_up_only_when_asked() {
        use crate::drafts::Spot;
        let mut scene = dm_plain(1280, 800);
        let kept = stellarr_client::drafts::Draft {
            files: vec![Source::Path("stary.png".into()).into()],
            ..Default::default()
        };
        scene.put_draft(Spot::Direct("dm"), &kept);
        assert!(scene.take_private_uploads().is_empty() && !scene.social.files_up());
        dm_press(&mut scene, Button::Chip(0, Part::Retry));
        assert_eq!(asked(&all_up(&mut scene)).len(), 1);
        assert!(scene.social.files_up());
    }

    #[test]
    fn a_chip_dragged_over_another_takes_its_place_in_the_message() {
        let mut scene = dm_plain(1280, 800);
        for name in ["a.png", "b.png", "c.png"] {
            drop_in(&mut scene, name);
        }
        all_up(&mut scene);
        let area = scene.social_area();
        let strip = scene.dm_strip(&scene.dm_row(area.x, area.width));
        let on = |n: usize| {
            let f = strip.chips[n].frame;
            (f.x + 12, f.y + 6)
        };
        let ((x, y), (to_x, to_y)) = (on(0), on(2));
        scene.event(Event::Move(x, y), 0);
        assert_eq!(scene.cursor(), Cursor::Grab);
        scene.event(Event::Down, 0);
        scene.event(Event::Move(to_x, to_y), 0);
        assert_eq!(scene.cursor(), Cursor::Grabbing);
        scene.draw(&mut Surface::new(1280, 800));
        scene.event(Event::Up, 0);
        assert_eq!(scene.social.file_names(), ["b.png", "c.png", "a.png"]);
        scene.give_field_keys(true);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::SendFile { files, .. })) if files == scene.social.files
        ));
    }

    #[test]
    fn files_cap_at_ten_and_stand_between_the_messages_and_the_field() {
        for (w, h) in [(320, 300), (390, 844), (1280, 720)] {
            let mut scene = chat();
            scene.resize(w, h);
            scene.open_social();
            scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
            scene.social_result(View::Unlocked("dm".into(), page(true)));
            scene.give_field_keys(true);
            for i in 0..11 {
                drop_in(&mut scene, &format!("photo-{i}.png"));
            }
            assert_eq!(scene.social.files.len(), MAX_ATTACHMENTS);
            assert_eq!(scene.social.unsent, web!("composer.attachmentLimit"));
            all_up(&mut scene);
            // Until the next change the refusal has a line under the field.
            scene.social.unsent = "";
            let area = scene.social_area();
            let row = scene.dm_row(area.x, area.width);
            let strip = scene.dm_strip(&row);
            assert_eq!(strip.chips.len() + strip.more, MAX_ATTACHMENTS);
            // They all show, as long as the messages keep a line.
            assert_eq!(strip.more == 0, h > 300, "{w}");
            assert!(strip.chips[0].frame.y >= room::HEAD + 40, "{w}");
            let controls = scene.social_buttons();
            for placed in &strip.chips {
                let f = placed.frame;
                assert!(
                    f.x >= area.x && f.x + f.width as i32 <= area.end,
                    "{w}: {f:?}"
                );
                assert!(f.y >= area.bottom && f.y + f.height as i32 <= row.frame.y);
                let remove = Button::Chip(placed.n, Part::Remove);
                let covered = |(b, r, _): &(Button, Rect, &str)| {
                    placed.remove.intersection(*r).is_some() && *b != remove
                };
                assert!(!controls.iter().any(covered), "{w}");
            }
            dm_press(&mut scene, Button::Chip(0, Part::Remove));
            scene.give_field_keys(true);
            scene.event(Event::Key(Key::Enter), 0);
            let Some(Action::Social(Op::Sealed { files, key, .. })) = scene.take_action() else {
                panic!()
            };
            assert_eq!(files.len(), 9);
            assert!(files.iter().all(|f| f.source.name() != "photo-0.png"));
            scene.social_result(View::Error("cancelled"));
            scene.event(Event::Key(Key::Enter), 0);
            assert!(
                matches!(scene.take_action(),Some(Action::Social(Op::Sealed{key:retry,files:again,..})) if key == retry && files==again)
            );
        }
    }
}
