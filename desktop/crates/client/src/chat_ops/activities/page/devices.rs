//! The two devices a page may use once the person says so, as the web's host
//! gives them (sdk/host/media-host.js): the microphone's level and a picture
//! of the camera. A page never gets the device itself. The host page asks
//! with a number of its own for each question; the app answers with it.
use super::*;

/// A device a page may ask for, in the order the web lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Device {
    CameraTile,
    MicrophoneLevel,
}
impl Device {
    pub const ALL: [Self; 2] = [Self::CameraTile, Self::MicrophoneLevel];
    fn name(self) -> &'static str {
        match self {
            Self::CameraTile => "cameraTile",
            Self::MicrophoneLevel => "microphoneLevel",
        }
    }
    /// The permission its package declares for it.
    pub fn permission(self) -> &'static str {
        match self {
            Self::CameraTile => "media.cameraTile",
            Self::MicrophoneLevel => "media.microphoneLevel",
        }
    }
    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|d| d.name() == name)
    }
}

/// What the host page wants of a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceAsk {
    /// Ask the person whether the activity may have it.
    Ask,
    /// Open it, which the person allowed.
    Open,
    /// Withdraw the question, or let the device go.
    Close,
}

/// `{"kind":"device","op":"ask"|"open"|"close","device":…,"id":…}`.
pub(super) fn asked(body: &Value) -> Option<Local> {
    let ask = match body["op"].as_str()? {
        "ask" => DeviceAsk::Ask,
        "open" => DeviceAsk::Open,
        "close" => DeviceAsk::Close,
        _ => return None,
    };
    let device = Device::named(body["device"].as_str()?)?;
    let id = u32::try_from(body["id"].as_u64()?).ok()?;
    Some(Local::Device(ask, device, id))
}

/// The app's word on a question or a device, by the question's number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceWord {
    /// The person's answer.
    Allowed(bool),
    Opened,
    /// It did not open, or went away.
    Ended,
}
/// What the app pushes to the host page (`ToHelper::Push` body) for it.
pub fn device_push(id: u32, word: DeviceWord) -> String {
    let (key, value) = match word {
        DeviceWord::Allowed(yes) => ("allowed", yes),
        DeviceWord::Opened => ("opened", true),
        DeviceWord::Ended => ("ended", true),
    };
    json!({"device":{"id":id, key:value}}).to_string()
}
/// What it pushes when a device is stopped for the activity: by the person,
/// or the camera with the call's own (`camera_off`).
pub fn stop_push(device: Device, camera_off: bool) -> String {
    let reason = if camera_off { "camera-off" } else { "stopped" };
    json!({"stop":{"device":device.name(),"reason":reason}}).to_string()
}
/// What it pushes for the microphone's level, 0 to 1.
pub fn level_push(level: f32) -> String {
    let level = if level.is_finite() {
        level.clamp(0.0, 1.0)
    } else {
        0.0
    };
    json!({ "level": level }).to_string()
}

#[test]
fn the_host_page_and_the_app_agree_on_the_devices_words() {
    let ask = |op: &str, device: &str, id: &str| {
        local(&format!(
            r#"{{"kind":"device","op":"{op}","device":"{device}","id":{id}}}"#
        ))
    };
    for (op, ask_) in [
        ("ask", DeviceAsk::Ask),
        ("open", DeviceAsk::Open),
        ("close", DeviceAsk::Close),
    ] {
        for device in Device::ALL {
            assert_eq!(
                ask(op, device.name(), "7"),
                Some(Local::Device(ask_, device, 7))
            );
        }
    }
    for wrong in [
        ask("steal", "cameraTile", "7"),
        ask("ask", "microphone", "7"),
        ask("ask", "cameraTile", "-1"),
        ask("ask", "cameraTile", "1.5"),
        ask("ask", "cameraTile", "4294967296"),
    ] {
        assert_eq!(wrong, None);
    }
    let read = |body: String| serde_json::from_str::<Value>(&body).unwrap();
    assert_eq!(
        read(device_push(7, DeviceWord::Allowed(false))),
        json!({"device":{"id":7,"allowed":false}})
    );
    assert_eq!(
        read(device_push(8, DeviceWord::Ended)),
        json!({"device":{"id":8,"ended":true}})
    );
    assert_eq!(
        read(stop_push(Device::CameraTile, true)),
        json!({"stop":{"device":"cameraTile","reason":"camera-off"}})
    );
    assert_eq!(read(level_push(0.5)), json!({"level":0.5}));
    assert_eq!(read(level_push(f32::NAN)), json!({"level":0.0}));
    // No level is taken for the game's volume, which the sound follows.
    assert_eq!(volume_pushed(&level_push(0.5)), None);
}
