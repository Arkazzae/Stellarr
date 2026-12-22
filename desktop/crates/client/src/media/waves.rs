//! The waveforms of the sounds in messages, measured before anyone presses
//! play, as the web's `useAudioPeaks`. The scene names the sounds near its
//! view; each is fetched into memory, measured and let go.
use super::peaks::{self, Meter};
use crate::{
    Event, Output,
    http::{Api, valid_id},
    images::{download, stills::follow},
    voice::player,
};
use tokio::sync::watch;

/// The shape of a larger sound is not worth the bytes, as on the web: it is
/// measured once it plays.
pub const MAX: u64 = 12 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Wave {
    pub peaks: Vec<f32>,
    /// The exact length.
    pub seconds: f64,
}
/// Decodes the whole sound once. None when nothing here reads it.
pub(super) fn measured(bytes: &[u8]) -> Option<Wave> {
    let mut meter = Meter::default();
    let mut rate = 0;
    player::survey(bytes, |block, hz| {
        meter.push(block);
        rate = hz;
    })
    .ok()?;
    (!meter.is_empty()).then(|| Wave {
        peaks: meter.peaks(peaks::BAR_COUNT),
        seconds: meter.len() as f64 / f64::from(rate),
    })
}

async fn fetch(api: &Api, id: String) -> Option<Wave> {
    if !valid_id(&id) {
        return None;
    }
    let bytes = download(api, &format!("/assets/{id}"), MAX as usize).await?;
    tokio::task::spawn_blocking(move || measured(&bytes))
        .await
        .ok()?
}
pub(crate) async fn serve(api: Api, wanted: watch::Receiver<Vec<String>>, out: &Output) {
    follow(wanted, 2, |id| fetch(&api, id), Event::Wave, out).await
}
