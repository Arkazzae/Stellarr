use super::*;
use std::path::Path;
#[cfg(test)]
use stellarr_client::chat_ops::MAX_ATTACHMENTS;
use stellarr_client::chat_ops::uploads::Source;

impl ChatScene {
    /// A file dropped or picked joins the open field's chips, the
    /// channel's or the thread's, as the web's composer takes it; the plus
    /// menu closes behind it. False when no field takes files now.
    pub(super) fn add_file(&mut self, path: &Path) -> bool {
        if !self.chips_take_drop() {
            return false;
        }
        if self.tools.is_open() {
            self.tools = Tools::default();
        }
        self.add_chip(Source::Path(path.to_path_buf()));
        true
    }
}

#[test]
fn channel_drops_become_chips_and_the_eleventh_is_refused() {
    let mut scene = ChatScene::connected(
        420,
        640,
        "Home".into(),
        "Me".into(),
        vec!["one".into(), "two".into()],
    );
    scene.open_attach();
    scene.event(Event::Drop("first.png".into()), 0);
    // The menu closes behind the file, and the caption stays in the field.
    assert!(!scene.tools.is_open());
    scene.focus.focused = Some(Control::Input);
    scene.event(Event::Text("opis".into()), 0);
    for n in 2..=11 {
        scene.event(Event::Drop(format!("{n}.png").into()), 0);
    }
    assert_eq!(scene.chips.list(0).len(), MAX_ATTACHMENTS);
    assert_eq!(
        scene.live.as_ref().unwrap().notice,
        web!("composer.attachmentLimit")
    );
    let ops = scene.take_uploads();
    assert_eq!(ops.len(), MAX_ATTACHMENTS);
    assert!(matches!(&ops[0], (0, Op::Attach(_, Source::Path(p))) if p == Path::new("first.png")));
    assert!(scene.take_action().is_none());
    assert_eq!(scene.room().draft.body, "opis");
    // Another channel's field has none of them.
    scene.active = 1;
    assert!(!scene.chips.any(1));
}
