use super::super::tests::{ADMIN, click, opened};
use super::*;

/// One see-through pixel.
const GIF: &[u8] = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff!\xf9\x04\x01\0\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;";
/// A picture in a file called `name`, in a folder of this test's own.
fn picture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("stellarr-emoji-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, GIF).unwrap();
    path
}
fn code(s: &ChatScene) -> &str {
    &s.sheet.field(LOOSE).unwrap().body
}

#[test]
fn a_picked_file_is_named_before_it_is_sent() {
    let mut s = opened(1280, 800, ADMIN, "me", Pane::Emoji);
    let upload = Hit::Act(Act::UploadEmoji);
    click(&mut s, upload.clone());
    assert_eq!(s.take_action(), Some(Action::BrowseImage));
    // What the server would not take is refused at once.
    let words = std::env::temp_dir().join(format!("stellarr-emoji-{}.png", std::process::id()));
    std::fs::write(&words, "no picture").unwrap();
    s.image_selected(words.clone(), || {});
    std::fs::remove_file(words).unwrap();
    assert!(!s.sheet.error.is_empty() && s.sheet.adding.file.is_none());

    click(&mut s, upload);
    assert_eq!(s.take_action(), Some(Action::BrowseImage));
    let path = picture("Żółta Żaba (2).gif");
    s.image_selected(path.clone(), || {});
    assert_eq!(code(&s), "zo_ta_zaba_2");
    assert!(s.sheet.adding.file.as_ref().unwrap().picture.is_some());
    // Only what a code may hold gets in.
    s.event(Event::Text("-Ą B!".into()), 0);
    assert_eq!(code(&s), "zo_ta_zaba_2b");
    s.event(Event::Key(Key::Enter), 0);
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Assets(Assets::Upload(Image::Emoji(code), sent)))))
            if code == "zo_ta_zaba_2b" && sent == path
    ));
    // It stays as it was sent, and is there to send again when refused.
    s.event(Event::Text("x".into()), 0);
    assert_eq!(code(&s), "zo_ta_zaba_2b");
    s.chat_result(0, ResultView::Error("Ten kod emoji jest już zajęty."));
    assert!(!s.sheet.error.is_empty() && !s.sheet.adding.sending);
    s.event(Event::Text("x".into()), 0);
    assert_eq!(code(&s), "zo_ta_zaba_2bx");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_long_code_is_cut_where_its_tile_ends() {
    assert_eq!(fitted(":frog:", 12, 100), ":frog:");
    let cut = fitted(":a_very_long_name:", 12, 60);
    assert!(cut.ends_with('…') && mono::width(&cut, 12) <= 60);
    assert_eq!(fitted(":frog:", 12, 0), "…");
}

#[test]
fn on_a_phone_the_editors_buttons_share_its_width() {
    let mut s = opened(420, 720, ADMIN, "me", Pane::Emoji);
    click(&mut s, Hit::Act(Act::UploadEmoji));
    s.take_action();
    let path = picture("phone.gif");
    s.image_selected(path.clone(), || {});
    std::fs::remove_file(path).unwrap();
    let f = s.sheet_frame();
    let ways = [Act::CancelEmoji, Act::SaveEmoji];
    let [cancel, save] = ways.map(|a| f.rect(&Hit::Act(a)).unwrap().0);
    assert_eq!((cancel.x, cancel.width, cancel.height), (33, 169, 44));
    assert_eq!(save, Rect::new(33 + 169 + 8, cancel.y, 169, 44));
}
