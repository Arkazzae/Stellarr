//! The count on the app's icon: the private messages and mentions the
//! account has not read, over all its servers, as the server counts them for
//! the web's installed app.
use crate::{ResultWire, http};
use std::time::{Duration, Instant};

/// The count and the moment it was asked for: what was read before then is
/// not in it any more, what came since may be missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Badge {
    pub unread: u32,
    pub asked: Instant,
}
/// Whether this hub event may have changed the count.
pub(crate) fn stirred(name: &str) -> bool {
    matches!(
        name,
        "NotificationInboxChanged" | "SocialChanged" | "ChannelReadChanged"
    )
}
/// Asks a moment later: one message stirs it more than once.
pub(crate) async fn read(api: std::sync::Arc<http::Api>) -> ResultWire<Badge> {
    #[derive(serde::Deserialize)]
    struct Count {
        unread: u32,
    }
    tokio::time::sleep(Duration::from_millis(180)).await;
    let asked = Instant::now();
    let url = format!("{}/api/me/app-badge", api.origin);
    let count: Count = http::read(api.session(api.client.get(url))).await?;
    let unread = count.unread;
    Ok(Badge { unread, asked })
}

/// Puts `count` on the app's icon in the Dock, or takes it off when empty.
#[cfg(target_os = "macos")]
pub fn dock(count: &str) {
    let Some(main) = objc2::MainThreadMarker::new() else {
        return;
    };
    let count = (!count.is_empty()).then(|| objc2_foundation::NSString::from_str(count));
    objc2_app_kit::NSApplication::sharedApplication(main)
        .dockTile()
        .setBadgeLabel(count.as_deref());
}

/// Lays a picture of `size` × `size` straight RGBA pixels over the taskbar
/// button of a window of this app's, or takes it off. The taskbar reads
/// `says` out for it.
#[cfg(windows)]
pub fn overlay(window: isize, picture: Option<(u32, &[u8])>, says: &str) -> bool {
    use windows::{
        Win32::{
            Foundation::{HINSTANCE, HWND},
            System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            UI::{
                Shell::{ITaskbarList3, TaskbarList},
                WindowsAndMessaging::{CreateIcon, DestroyIcon, HICON},
            },
        },
        core::HSTRING,
    };
    // SAFETY: a system class with the interface asked for. The window's
    // thread, which calls this, has COM up.
    let bar: ITaskbarList3 =
        match unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) } {
            Ok(bar) => bar,
            Err(_) => return false,
        };
    let icon = match picture {
        None => HICON::default(),
        Some((size, rgba)) => {
            let side = size as usize;
            if rgba.len() != side * side * 4 {
                return false;
            }
            let (pixels, _) = rgba.as_chunks::<4>();
            let colors: Vec<u8> = pixels
                .iter()
                .flat_map(|&[r, g, b, a]| [b, g, r, a])
                .collect();
            // Rows of a one-bit mask are whole words; the alpha decides.
            let mask = vec![0u8; side.div_ceil(16) * 2 * side];
            // SAFETY: both buffers hold `size` rows of the depth given.
            match unsafe {
                CreateIcon(
                    HINSTANCE::default(),
                    size as i32,
                    size as i32,
                    1,
                    32,
                    mask.as_ptr(),
                    colors.as_ptr(),
                )
            } {
                Ok(icon) => icon,
                Err(_) => return false,
            }
        }
    };
    // SAFETY: the taskbar checks the window and copies the icon and the text.
    let laid = unsafe {
        bar.HrInit()
            .and_then(|()| bar.SetOverlayIcon(HWND(window as _), icon, &HSTRING::from(says)))
    };
    if !icon.is_invalid() {
        // SAFETY: made above, and the taskbar has its own copy.
        let _ = unsafe { DestroyIcon(icon) };
    }
    laid.is_ok()
}
