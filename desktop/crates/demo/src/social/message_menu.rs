//! A right click on a message of the open conversation raises the web's
//! message menu as `DmChat` has it: with no actions, so only saving the file
//! under the pointer, copying the words and, in developer mode, the
//! message's ID.
use super::*;
use crate::transcript::DmTarget;

impl ChatScene {
    /// The open menu takes every input; a right click on a message raises
    /// it. True when the event is spent.
    pub(super) fn dm_message_menu_event(&mut self, e: &Event) -> bool {
        if self.dm_menu_open() && self.message_menu_event(e) {
            return true;
        }
        if !matches!(e, Event::Secondary) {
            return false;
        }
        let Some((x, y)) = self.pointer else {
            return false;
        };
        let Some((id, target)) = self.dm_message_at(x, y) else {
            return false;
        };
        self.open_dm_menu(id, (x, y), target)
    }
    /// The message under the pointer and what its menu works on.
    fn dm_message_at(&self, x: i32, y: i32) -> Option<(String, DmTarget)> {
        let p = &self.social;
        if self.rail_only() || !self.talk_shown() || self.talk_covered() || p.security.is_some() {
            return None;
        }
        let (_, page) = p.conversation.as_ref()?;
        let area = self.social_area();
        let visible = area.file_grid(p.files.len()).2;
        if !Rect::new(area.x, room::TOP, area.width, visible.max(0) as u32).contains(x, y) {
            return None;
        }
        let lines = p.owned_lines(area.width);
        let top = room::TOP + visible - 22 * lines.len() as i32 + p.scroll;
        let k = usize::try_from((y - top).div_euclid(22)).ok()?;
        // The author's line is the head, outside the message itself.
        let (.., user, owner) = lines.get(k)?;
        if user.is_some() {
            return None;
        }
        let message = page.messages.get((*owner)?)?;
        let sealed = message.encrypted.is_some() && !message.decrypted;
        let text = (!sealed && !message.content.trim().is_empty()).then(|| message.content.clone());
        Some((
            message.id.clone(),
            DmTarget {
                text,
                file: file_at(page, &lines, k),
            },
        ))
    }
    /// Saves a file as its own line in the conversation does.
    pub(crate) fn run_dm_file(&mut self, op: Op) {
        let button = Button::Run(op);
        self.social.hover = Some(button.clone());
        self.social.pressed = Some(button);
        self.social_event(Event::Up);
    }
}

/// The download of the file drawn at line `k`: its own line, the line of
/// its picture, or the preview of a sealed picture, whose download sits
/// beside it.
fn file_at(page: &Page, lines: &[OwnedLine<'_>], k: usize) -> Option<Op> {
    let owner = lines.get(k)?.3;
    // A picture spans its line and the four under it; its download follows.
    let picture = (k.saturating_sub(4)..=k)
        .rev()
        .find(|&j| lines[j].1 == SOFT && lines[j].3 == owner);
    let at = match picture {
        Some(j) => (j..lines.len()).find(|&n| lines[n].1 == MINT)?,
        None if lines[k].1 == MINT => k,
        None => return None,
    };
    // The file lines in order, as the conversation's buttons pair them.
    let ops = page.messages.iter().flat_map(|m| {
        m.private_previews()
            .chain(m.downloads())
            .map(|(_, op)| op)
            .chain(m.plain_files().map(|file| Op::SaveFile(Box::new(file))))
    });
    let op = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.1 == MINT)
        .zip(ops)
        .find(|((n, _), _)| *n == at)
        .map(|(_, op)| op)?;
    match op {
        // A sealed picture's preview: its download, found by the file.
        Op::Preview(conversation, author, message, sealed, file) => {
            let m = page.messages.get(owner?)?;
            m.downloads().map(|(_, op)| op).find(|op| {
                matches!(op, Op::Download(c, a, id, s, f)
                    if *c == conversation && *a == author && *id == message
                        && *s == sealed && *f == file)
            })
        }
        op @ (Op::Download(..) | Op::SaveFile(_)) => Some(op),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::social::tests::{chat, page, state};
    use stellarr_client::social::Encryption;

    /// A plain conversation whose newest message carries a file.
    fn open(developer: bool) -> ChatScene {
        let mut scene = chat();
        scene.shell.developer = developer;
        scene.open_social();
        scene.take_action();
        let mut list = state();
        list.conversations[0].encryption = Some(Encryption {
            state: "off".into(),
            requested_by_id: None,
            enabled_at: None,
            current_epoch_id: None,
        });
        let mut page = page(true);
        for m in &mut page.messages {
            m.encrypted = None;
            m.decrypted = false;
        }
        page.messages[5].attachments = vec![serde_json::json!({
            "id": "f1", "name": "trasa.gpx", "size": 10, "contentType": "text/plain"
        })];
        // The one before it never opened here.
        page.messages[4].encrypted = Some(Default::default());
        scene.social_result(View::Conversation(list, "dm".into(), page));
        scene
    }
    /// The middle of the first line of message `m` drawn in `color`.
    fn line(scene: &ChatScene, m: usize, color: Color) -> (i32, i32) {
        let area = scene.social_area();
        let visible = area.file_grid(scene.social.files.len()).2;
        let lines = scene.social.owned_lines(area.width);
        let top = room::TOP + visible - 22 * lines.len() as i32 + scene.social.scroll;
        let k = lines
            .iter()
            .position(|l| l.3 == Some(m) && l.1 == color && l.2.is_none())
            .unwrap();
        (area.x + 60, top + 22 * k as i32 + 11)
    }
    fn right_click(scene: &mut ChatScene, (x, y): (i32, i32)) {
        scene.event(Event::Move(x, y), 0);
        scene.event(Event::Secondary, 0);
    }
    fn labels(scene: &ChatScene) -> Vec<&'static str> {
        scene
            .message_menu_nodes()
            .map(|(_, items)| items.into_iter().map(|i| i.2).collect())
            .unwrap_or_default()
    }
    fn choose(scene: &mut ChatScene, n: usize) {
        for _ in 0..=n {
            scene.event(Event::Key(Key::Down), 0);
        }
        scene.event(Event::Key(Key::Enter), 0);
    }

    #[test]
    fn a_message_offers_its_file_and_its_words_and_no_actions() {
        let mut scene = open(false);
        let at = line(&scene, 5, MINT);
        right_click(&mut scene, at);
        assert_eq!(
            labels(&scene),
            [web!("common.download"), web!("message.action.copyText")]
        );
        choose(&mut scene, 0);
        assert!(!scene.dm_menu_open());
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::SaveFile(f))) if f.id == "f1"
        ));
        // Its words: only copying.
        let at = line(&scene, 3, INK);
        right_click(&mut scene, at);
        assert_eq!(labels(&scene), [web!("message.action.copyText")]);
        choose(&mut scene, 0);
        assert_eq!(
            scene.take_action(),
            Some(Action::Copy("Znalazłem! Pamiętasz ten różowy świt?".into()))
        );
    }

    #[test]
    fn a_sealed_notice_has_no_menu_and_the_id_is_for_developers() {
        // The message that never opened here is the sealed notice, which
        // is no message of its own to copy from.
        let notice = |scene: &ChatScene| {
            let area = scene.social_area();
            let visible = area.file_grid(scene.social.files.len()).2;
            let lines = scene.social.owned_lines(area.width);
            let top = room::TOP + visible - 22 * lines.len() as i32 + scene.social.scroll;
            let k = lines
                .iter()
                .position(|l| l.0 == "4" && l.1 == notices::NOTE)
                .unwrap();
            (area.x + 60, top + 22 * k as i32 + 11)
        };
        for developer in [false, true] {
            let mut scene = open(developer);
            let at = notice(&scene);
            right_click(&mut scene, at);
            assert!(!scene.dm_menu_open(), "nothing to offer");
        }
        let mut scene = open(true);
        let at = line(&scene, 3, INK);
        right_click(&mut scene, at);
        assert_eq!(
            labels(&scene),
            [
                web!("message.action.copyText"),
                web!("message.action.copyId")
            ]
        );
        choose(&mut scene, 1);
        assert_eq!(scene.take_action(), Some(Action::Copy("3".into())));
        // Escape closes the menu and leaves the conversation open.
        let at = line(&scene, 3, INK);
        right_click(&mut scene, at);
        assert!(scene.dm_menu_open());
        scene.event(Event::Key(Key::Escape), 0);
        assert!(!scene.dm_menu_open() && scene.social.conversation.is_some());
        // Nothing of it stays over the channel.
        right_click(&mut scene, at);
        scene.social.open = false;
        let mut s = Surface::new(960, 640);
        scene.draw(&mut s);
        assert!(scene.message_menu_nodes().is_none());
    }
}
