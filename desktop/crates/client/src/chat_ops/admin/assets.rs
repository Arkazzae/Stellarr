use super::*;
use crate::images::crop::Framed;
use crate::images::emoji::Icon;
use image::ImageFormat;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Emoji {
    pub id: String,
    pub shortcode: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Image {
    Icon(Option<String>),
    Emoji(String),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    List,
    Upload(Image, PathBuf),
    RemoveIcon(String),
    DeleteEmoji(Emoji),
}
#[derive(Debug)]
pub struct View {
    pub server: Server,
    pub emoji: Vec<Emoji>,
}

pub fn shortcode(input: &str) -> ResultWire<String> {
    let s = input.trim().trim_matches(':').to_ascii_lowercase();
    if !(2..=32).contains(&s.len()) || !s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
        return Err("Kod musi zawierać 2–32 znaki z grupy a–z, 0–9 i _.");
    }
    Ok(s)
}
const BAD: &str = "Wybierz poprawny obraz PNG, JPEG, GIF lub WebP.";
const SIZE: &str = "Pusty lub zbyt duży obraz.";
const EMOJI_LIMIT: u64 = 512 * 1024;
/// A picked file once it is an image the server takes, up to `limit` bytes.
fn image_file(path: &Path, limit: u64) -> ResultWire<(Vec<u8>, ImageFormat)> {
    let meta = path.symlink_metadata().map_err(|_| BAD)?;
    if !meta.is_file() {
        return Err(BAD);
    }
    if !(1..=limit).contains(&meta.len()) {
        return Err(SIZE);
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| BAD)?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| BAD)?;
    if bytes.len() as u64 != meta.len() {
        return Err(SIZE);
    }
    let format = image::guess_format(&bytes).map_err(|_| BAD)?;
    if extension(format).is_none() || ImageFormat::from_path(path).ok() != Some(format) {
        return Err(BAD);
    }
    Ok((bytes, format))
}
fn extension(format: ImageFormat) -> Option<&'static str> {
    Some(match format {
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Png => "png",
        ImageFormat::WebP => "webp",
        ImageFormat::Gif => "gif",
        _ => return None,
    })
}
/// How a file picked as an emoji looks, before it is sent. There is nothing
/// to show for one the server takes and this client cannot draw.
pub fn emoji_file(path: &Path) -> ResultWire<Option<Icon>> {
    let (bytes, _) = image_file(path, EMOJI_LIMIT)?;
    Ok(crate::images::emoji::decode(bytes, 112))
}
fn image_part(path: &Path, limit: u64) -> ResultWire<Part> {
    let (bytes, format) = image_file(path, limit)?;
    let ext = extension(format).ok_or(BAD)?;
    let (w, h) = image::ImageReader::with_format(std::io::Cursor::new(&bytes), format)
        .into_dimensions()
        .map_err(|_| BAD)?;
    if w == 0 || h == 0 {
        return Err(BAD);
    }
    Part::bytes(bytes)
        .file_name(format!("upload.{ext}"))
        .mime_str(format.to_mime_type())
        .map_err(|_| BAD)
}

async fn load(api: &Api, scope: &Scope) -> ResultWire<View> {
    let server = access::menu(api, scope).await?.server;
    let emoji: Vec<Emoji> =
        read(api.session(api.client.get(format!("{}/api/emoji", api.origin)))).await?;
    if emoji.iter().any(|e| !valid_id(&e.id)) {
        return Err(INVALID);
    }
    Ok(View { server, emoji })
}
pub(super) async fn execute(api: &Api, scope: &Scope, action: Action) -> ResultWire<View> {
    let current = load(api, scope).await?;
    let icon = format!("{}/api/admin/server/icon", api.origin);
    let emoji = format!("{}/api/emoji", api.origin);
    const STALE: &str = "Lista grafik zmieniła się. Sprawdź ją ponownie.";
    let req = match action {
        Action::List => return Ok(current),
        Action::RemoveIcon(expected) => {
            if current.server.icon_url.as_ref() != Some(&expected) {
                return Err(STALE);
            }
            api.client.delete(icon)
        }
        Action::DeleteEmoji(entry) => {
            if !current.emoji.contains(&entry) {
                return Err(STALE);
            }
            api.client.delete(format!("{emoji}/{}", entry.id))
        }
        Action::Upload(target, path) => {
            let (url, limit, form) = match target {
                Image::Icon(expected) => {
                    if expected != current.server.icon_url {
                        return Err(STALE);
                    }
                    (icon, 4 * 1024 * 1024, Form::new())
                }
                Image::Emoji(name) => {
                    let name = shortcode(&name)?;
                    if current
                        .emoji
                        .iter()
                        .any(|e| e.shortcode.trim_matches(':') == name)
                    {
                        return Err("Ten kod emoji jest już zajęty.");
                    }
                    (emoji, EMOJI_LIMIT, Form::new().text("shortcode", name))
                }
            };
            let part = tokio::task::spawn_blocking(move || image_part(&path, limit))
                .await
                .map_err(|_| INVALID)??;
            api.client.post(url).multipart(form.part("file", part))
        }
    };
    checked(api.session(req)).await?;
    load(api, scope).await
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Picture {
    Avatar,
    Banner,
    Wallpaper,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pictures {
    avatar_url: Option<String>,
    banner_url: Option<String>,
    wallpaper_url: Option<String>,
}
impl Picture {
    pub fn url(self, a: &Account) -> Option<&str> {
        match self {
            Self::Avatar => a.pictures.avatar_url.as_deref(),
            Self::Banner => a.pictures.banner_url.as_deref(),
            Self::Wallpaper => a.pictures.wallpaper_url.as_deref(),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Avatar => crate::tr!("Awatar", "Avatar", "Avatar"),
            Self::Banner => crate::tr!("Baner", "Banner", "Banner"),
            Self::Wallpaper => crate::tr!("Tapeta", "Wallpaper", "Hintergrund"),
        }
    }
    pub fn mib(self) -> u64 {
        if self == Self::Avatar { 4 } else { 8 }
    }
}
#[cfg(feature = "fixtures")]
impl Account {
    pub fn with_picture(mut self, kind: Picture, url: Option<&str>) -> Self {
        let p = &mut self.pictures;
        *match kind {
            Picture::Avatar => &mut p.avatar_url,
            Picture::Banner => &mut p.banner_url,
            Picture::Wallpaper => &mut p.wallpaper_url,
        } = url.map(str::to_owned);
        self
    }
}
pub(super) async fn picture(
    api: &Api,
    scope: &Scope,
    kind: Picture,
    expected: Option<String>,
    path: Option<PathBuf>,
) -> ResultWire<Account> {
    let current: Account =
        read(api.session(api.client.get(format!("{}/api/me", api.origin)))).await?;
    if current.id != scope.user_id || kind.url(&current) != expected.as_deref() {
        return Err("Obraz się zmienił. Odśwież profil.");
    }
    let name = match kind {
        Picture::Avatar => "avatar",
        Picture::Banner => "banner",
        // Prepared first: see `wallpaper.rs`.
        Picture::Wallpaper => return Err(INVALID),
    };
    let url = format!("{}/api/me/images/{name}", api.origin);
    let upload = path.is_some();
    let req = if let Some(path) = path {
        let part = tokio::task::spawn_blocking(move || image_part(&path, kind.mib() * 1024 * 1024))
            .await
            .map_err(|_| INVALID)??;
        api.client
            .post(url)
            .multipart(Form::new().part("file", part))
    } else if expected.is_some() {
        api.client.delete(url)
    } else {
        return Err(INVALID);
    };
    let account: Account = read(api.session(req)).await?;
    if kind.url(&account).is_some() != upload {
        return Err(INVALID);
    }
    Ok(account)
}
/// Puts the picture at `path` behind the profile, or takes the one there
/// away. As on the web, it takes the place of whatever is there by now.
pub(super) async fn banner(api: &Api, path: Option<PathBuf>) -> ResultWire<Account> {
    let url = format!("{}/api/me/images/banner", api.origin);
    let put = path.is_some();
    let send = if let Some(path) = path {
        let limit = Picture::Banner.mib() * 1024 * 1024;
        let part = tokio::task::spawn_blocking(move || image_part(&path, limit))
            .await
            .map_err(|_| INVALID)??;
        api.client
            .post(url)
            .multipart(Form::new().part("file", part))
    } else {
        api.client.delete(url)
    };
    let account: Account = read(api.session(send)).await?;
    if Picture::Banner.url(&account).is_some() != put {
        return Err(INVALID);
    }
    Ok(account)
}

/// Where a picture set on the crop card goes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Place {
    /// The person's own avatar.
    Avatar,
    /// The icon of the server that is open.
    Icon,
}
/// Sends a framed picture to its place. As on the web, it takes the place of
/// whatever is there by now.
pub(super) async fn framed(
    api: &Api,
    scope: &Scope,
    place: Place,
    picture: Framed,
) -> ResultWire<Panel> {
    let part = tokio::task::spawn_blocking(move || {
        let (bytes, format) = picture.file().ok_or(INVALID)?;
        let ext = format.extensions_str().first().ok_or(INVALID)?;
        Part::bytes(bytes)
            .file_name(format!("picture.{ext}"))
            .mime_str(format.to_mime_type())
            .map_err(|_| INVALID)
    })
    .await
    .map_err(|_| INVALID)??;
    let path = match place {
        Place::Avatar => "me/images/avatar",
        Place::Icon => "admin/server/icon",
    };
    let form = Form::new().part("file", part);
    let send = api.client.post(format!("{}/api/{path}", api.origin));
    let send = api.session(send.multipart(form));
    match place {
        Place::Avatar => {
            let account: Account = read(send).await?;
            if account.id != scope.user_id || Picture::Avatar.url(&account).is_none() {
                return Err(INVALID);
            }
            Ok(Panel::Account(account))
        }
        Place::Icon => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Icon {
                icon_url: String,
            }
            Ok(Panel::Icon(read::<Icon>(send).await?.icon_url))
        }
    }
}
