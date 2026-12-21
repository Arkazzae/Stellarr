//! The desktop portal's settings, over the session bus.
use super::Tell;
use futures_lite::StreamExt;
use zbus::{
    Proxy,
    connection::Builder,
    zvariant::{OwnedValue, Value},
};

const NAME: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";

/// Asked for motion to be reduced, by the desktops that say so in common.
const COMMON: (&str, &str) = ("org.freedesktop.appearance", "reduced-motion");
/// GNOME's switch for animations, which browsers follow through GTK.
const GNOME: (&str, &str) = ("org.gnome.desktop.interface", "enable-animations");

/// The thread listens for as long as the app runs.
pub(super) struct Watch;
impl Watch {
    pub(super) fn read(&self) -> Option<bool> {
        None
    }
}

pub(super) fn watch(tell: Tell) -> Option<Watch> {
    std::thread::Builder::new()
        .name("motion-setting".into())
        .spawn(move || {
            // Without a bus or a portal nothing asks for less motion.
            let _ = pollster::block_on(listen(|on| tell.say(on)));
        })
        .ok()?;
    Some(Watch)
}

async fn listen(say: impl Fn(bool)) -> zbus::Result<()> {
    let bus = Builder::session()?
        // Right after signing in the portal may still be starting.
        .method_timeout(std::time::Duration::from_secs(30))
        .build()
        .await?;
    let portal = Proxy::new(&bus, NAME, PATH, SETTINGS).await?;
    // Before reading, so that no change falls between the two.
    let mut changes = portal.receive_signal("SettingChanged").await?;
    let mut heard = Heard::default();
    for (namespace, key) in [COMMON, GNOME] {
        // `Read` rather than `ReadOne`, which older portals lack. A setting
        // the desktop does not have is an error.
        let value: zbus::Result<OwnedValue> = portal.call("Read", &(namespace, key)).await;
        if let Ok(value) = value {
            heard.hear(namespace, key, &value);
        }
    }
    say(heard.calm());
    while let Some(change) = changes.next().await {
        let body = change.body();
        let Ok((namespace, key, value)) = body.deserialize::<(&str, &str, Value)>() else {
            continue;
        };
        heard.hear(namespace, key, &value);
        say(heard.calm());
    }
    Ok(())
}

/// What the portal said of each setting; None for one it lacks.
#[derive(Debug, Default, PartialEq)]
struct Heard {
    common: Option<bool>,
    gnome: Option<bool>,
}

impl Heard {
    fn hear(&mut self, namespace: &str, key: &str, value: &Value<'_>) {
        // `Read` wraps its answer in one more variant.
        let mut value = value;
        while let Value::Value(inner) = value {
            value = inner;
        }
        match ((namespace, key), value) {
            // Any number but 1 is no preference.
            (COMMON, Value::U32(v)) => self.common = Some(*v == 1),
            (GNOME, Value::Bool(on)) => self.gnome = Some(!on),
            _ => {}
        }
    }

    /// Either is enough: a desktop that has the common setting may still
    /// have its animations switched off by the older one.
    fn calm(&self) -> bool {
        self.common == Some(true) || self.gnome == Some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(said: &[((&str, &str), Value<'_>)]) -> Heard {
        let mut heard = Heard::default();
        for ((namespace, key), value) in said {
            heard.hear(namespace, key, value);
        }
        heard
    }

    #[test]
    fn either_setting_asks_for_less_motion() {
        for (said, calm) in [
            (vec![], false),
            (vec![(COMMON, Value::U32(0))], false),
            (vec![(COMMON, Value::U32(1))], true),
            // Values to come are no preference.
            (vec![(COMMON, Value::U32(2))], false),
            (vec![(GNOME, Value::Bool(true))], false),
            (vec![(GNOME, Value::Bool(false))], true),
            (
                vec![(COMMON, Value::U32(0)), (GNOME, Value::Bool(false))],
                true,
            ),
            (
                vec![(COMMON, Value::U32(1)), (GNOME, Value::Bool(true))],
                true,
            ),
        ] {
            assert_eq!(heard(&said).calm(), calm, "{said:?}");
        }
    }

    #[test]
    fn a_change_replaces_what_was_heard() {
        let said = [(COMMON, Value::U32(1)), (COMMON, Value::U32(0))];
        assert!(!heard(&said).calm());
    }

    #[test]
    fn wrapped_foreign_and_mistyped_values_are_told_apart() {
        let wrapped = Value::Value(Box::new(Value::U32(1)));
        assert!(heard(&[(COMMON, wrapped)]).calm());
        let said = [
            (COMMON, Value::Bool(true)),
            (GNOME, Value::U32(0)),
            (("org.freedesktop.appearance", "contrast"), Value::U32(1)),
        ];
        assert_eq!(heard(&said), Heard::default());
    }

    /// Says that motion is reduced, and has no GNOME setting to read.
    struct Portal;
    #[zbus::interface(name = "org.freedesktop.portal.Settings")]
    impl Portal {
        fn read(&self, namespace: &str, key: &str) -> zbus::fdo::Result<OwnedValue> {
            if (namespace, key) != COMMON {
                return Err(zbus::fdo::Error::Failed("no such setting".into()));
            }
            let wrapped = Value::Value(Box::new(Value::U32(1)));
            wrapped
                .try_into()
                .map_err(|_| zbus::fdo::Error::Failed("no value".into()))
        }
    }

    /// `dbus-run-session -- cargo test -p stellarr-desktop portal -- --ignored`
    #[test]
    #[ignore = "needs a session bus without a portal, as dbus-run-session starts"]
    fn the_portal_is_read_and_followed() {
        let portal = pollster::block_on(async {
            let bus = Builder::session()?.name(NAME)?.serve_at(PATH, Portal)?;
            bus.build().await
        })
        .unwrap();
        let (said, heard) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            pollster::block_on(listen(|on| {
                let _ = said.send(on);
            }))
        });
        let next = || heard.recv_timeout(std::time::Duration::from_secs(10));
        assert_eq!(next(), Ok(true));
        for ((namespace, key), value, calm) in [
            (COMMON, Value::U32(0), false),
            (GNOME, Value::Bool(false), true),
            (GNOME, Value::Bool(true), false),
        ] {
            let change = (namespace, key, value);
            pollster::block_on(portal.emit_signal(
                None::<&str>,
                PATH,
                SETTINGS,
                "SettingChanged",
                &change,
            ))
            .unwrap();
            assert_eq!(next(), Ok(calm), "{namespace} {key}");
        }
    }
}
