use super::*;
use stellarr_client::chat_ops::{
    Op, ResultView,
    admin::{
        Panel, Request,
        assets::{Action, Image},
    },
};
use stellarr_client::images::Wall;
pub(super) async fn exercise(reader: &mut Reader, server: &Server) {
    let file = server.dir.join("asset.png");
    image::RgbImage::new(32, 32).save(&file).unwrap();
    use stellarr_client::chat_ops::admin::{assets::Picture, wallpaper::Source};
    for kind in [Picture::Avatar, Picture::Banner, Picture::Wallpaper] {
        let url = std::cell::RefCell::new(None);
        // The wallpaper is prepared on its own way and answers for itself.
        let request = |url: Option<String>, file: Option<std::path::PathBuf>| {
            Op::Admin(match kind {
                Picture::Wallpaper => Request::Wallpaper(file.map(Source::File)),
                _ => Request::Picture(kind, url, file),
            })
        };
        reader
            .operation(request(None, Some(file.clone())), |v| {
                let ResultView::Admin(
                    Panel::Account(account) | Panel::Wallpaper(account, _, false),
                ) = v
                else {
                    return false;
                };
                url.replace(kind.url(account).map(str::to_owned));
                kind.url(account).is_some()
            })
            .await;
        if kind == Picture::Wallpaper {
            reader
                .wait(
                    |event, _| matches!(event,Event::Wallpaper(Wall::Here(w)) if w.size()==(32,32)),
                )
                .await;
            use stellarr_client::chat_ops::appearance::{Backdrop, Change, Theme};
            let before = Theme::default();
            let after = Theme {
                wallpaper: Some(Backdrop {
                    shade: 50,
                    blur: 12,
                    placeholder: None,
                }),
                ..before.clone()
            };
            reader
                .appearance(Change {
                    before,
                    after: after.clone(),
                    reset: false,
                })
                .await;
            reader.operation(Op::Appearance,|v|matches!(v,ResultView::Theme(Some(theme)) if theme.wallpaper==after.wallpaper && theme.own && theme.selected().is_some_and(|c|c.name=="Harbor"))).await;
        }
        reader.operation(request(url.take(), None),|v|matches!(v,ResultView::Admin(Panel::Account(account) | Panel::Wallpaper(account, ..)) if kind.url(account).is_none())).await;
        if kind == Picture::Wallpaper {
            reader
                .wait(|event, _| matches!(event, Event::Wallpaper(Wall::None)))
                .await;
        }
    }
    // What the crop card sends: a square cut out, and a moving file whole.
    use stellarr_client::{chat_ops::admin::assets::Place, images::crop};
    let framed = |place, name: &str| {
        let path = server.dir.join(name);
        image::RgbImage::new(90, 60).save(&path).unwrap();
        crop::admit(&path).unwrap();
        let opened = crop::open(&path);
        let size = opened.picture.as_ref().unwrap().size;
        let part = (!opened.moves).then(|| crop::Framing::new(size).part());
        Op::Admin(Request::Framed(place, opened.framed(part)))
    };
    let avatar = std::cell::RefCell::new(None);
    for name in ["framed.png", "framed.gif"] {
        reader
            .operation(framed(Place::Avatar, name), |v| {
                let ResultView::Admin(Panel::Account(account)) = v else {
                    return false;
                };
                let url = Picture::Avatar.url(account).map(str::to_owned);
                let before = avatar.replace(url);
                avatar.borrow().is_some() && *avatar.borrow() != before
            })
            .await;
    }
    let remove = Request::Picture(Picture::Avatar, avatar.take(), None);
    reader
        .operation(Op::Admin(remove), |v| {
            matches!(v, ResultView::Admin(Panel::Account(account)) if Picture::Avatar.url(account).is_none())
        })
        .await;
    // A profile's background, put on and taken off without a word on the
    // one before; taking it off twice is no fault.
    for path in [Some(file.clone()), Some(file.clone()), None, None] {
        let put = path.is_some();
        reader
            .operation(Op::Admin(Request::Banner(path)), |v| {
                matches!(v, ResultView::Admin(Panel::Account(account)) if Picture::Banner.url(account).is_some() == put)
            })
            .await;
    }
    let op = |action| Op::Admin(Request::Assets(action));
    let icon = std::cell::RefCell::new(None);
    reader
        .operation(framed(Place::Icon, "framed.png"), |v| {
            let ResultView::Admin(Panel::Icon(url)) = v else {
                return false;
            };
            icon.replace(Some(url.clone()));
            true
        })
        .await;
    reader.operation(op(Action::RemoveIcon(icon.take().unwrap())),|v| matches!(v,ResultView::Admin(Panel::Assets(view)) if view.server.icon_url.is_none())).await;
    let emoji = std::cell::RefCell::new(None);
    reader
        .operation(
            op(Action::Upload(Image::Emoji(":NaTive:".into()), file)),
            |v| {
                let ResultView::Admin(Panel::Assets(view)) = v else {
                    return false;
                };
                emoji.replace(
                    view.emoji
                        .iter()
                        .find(|e| e.shortcode == ":native:")
                        .cloned(),
                );
                emoji.borrow().is_some()
            },
        )
        .await;
    reader.wait(|event,_| matches!(event,Event::EmojiImages(icons) if icons.get("native").is_some_and(|icon|icon.pixels.len()==(icon.width*icon.height*4) as usize))).await;
    assert!(
        reader
            .client
            .command(Command::Photo(stellarr_client::images::Photo {
                source: ":native:".into(),
                want: Default::default()
            }))
    );
    reader.wait(|event,_|matches!(event,Event::Photo(_,stellarr_client::images::PhotoResult::Loaded(p,_)) if p.frames[0].width==32)).await;
    reader.operation(op(Action::DeleteEmoji(emoji.take().unwrap())),|v| matches!(v,ResultView::Admin(Panel::Assets(view)) if view.emoji.iter().all(|e|e.shortcode!=":native:"))).await;
    reader
        .wait(|event, _| matches!(event,Event::EmojiImages(icons) if !icons.contains_key("native")))
        .await;
}
