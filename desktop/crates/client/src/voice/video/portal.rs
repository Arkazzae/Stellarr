//! XDG ScreenCast grants a single PipeWire node on a private remote.
//! Only the producer inherits the remote, on fd 0. No ambient PipeWire
//! connection, restore token, window name, or fallback to X11.
use super::*;
use ashpd::desktop::{
    PersistMode,
    screencast::{CursorMode, Screencast, SourceType},
};
use futures_util::StreamExt;

fn producer() -> ResultWire<Command> {
    let path = PathBuf::from(
        env::var_os("STELLARR_GST_LAUNCH").unwrap_or_else(|| "/usr/bin/gst-launch-1.0".into()),
    );
    if !path.is_absolute() || !path.is_file() {
        return Err(ERROR);
    }
    let mut cmd = Command::new(path);
    cmd.arg("-q")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    Ok(cmd)
}

/// GStreamer turning the screen into raw I420 pictures of a fixed box,
/// the picture fitted inside with borders, at most `fps` a second. The
/// colours are BT.601, as FFmpeg and the web convert them and as VP8 and
/// VP9 receivers read them; GStreamer would pick BT.709 above 576 lines.
fn stream(
    mut gst: Command,
    permit: &Permit,
    (width, height, fps): (u32, u32, u32),
) -> ResultWire<std::process::ChildStdout> {
    gst.args(["!", "videoconvert","!", "videoscale", "add-borders=true", "!", "videorate", "!",
        &format!("video/x-raw,format=I420,width={width},height={height},pixel-aspect-ratio=1/1,colorimetry=bt601,framerate={fps}/1"),
        "!","fdsink","fd=1","sync=false"]);
    permit.launch(gst, true).map(|(pipe, _)| pipe)
}

/// The box a portal's pictures are sent in: the preset's height at 16:9.
fn shape(p: profile::Profile) -> (u32, u32, u32) {
    let height = p.height & !1;
    ((height * 16 / 9 + 1) & !1, height, p.fps)
}

/// Asks the portal for a screen or window and gives its pictures, raw,
/// with their size. Waits for the person's choice, on the capture's
/// thread; the portal's own thread keeps the session until a stop or the
/// portal ends it, which revokes the permit.
pub(super) fn open(
    permit: Arc<Permit>,
    p: profile::Profile,
    window: bool,
) -> ResultWire<(std::process::ChildStdout, u32, u32)> {
    if window && permit.system {
        return Err(ERROR);
    }
    let gst = producer()?;
    let shape = shape(p);
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("screen-portal".into())
        .spawn(move || {
            // Keep the portal alive independently of blocking signalling writes.
            // Capture::drop or UI stop revokes both children and wakes the task.
            let guard = Process(permit);
            if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                rt.block_on(session(gst, &guard.0, shape, tx, window));
            }
        })
        .map_err(|_| ERROR)?;
    let pipe = rx
        .recv_timeout(Duration::from_secs(110))
        .map_err(|_| ERROR)?;
    Ok((pipe, shape.0, shape.1))
}

async fn session(
    mut gst: Command,
    permit: &Permit,
    shape: (u32, u32, u32),
    tx: SyncSender<std::process::ChildStdout>,
    window: bool,
) {
    let mut stop = permit.stopped.subscribe();
    if permit.revoked() {
        return;
    }
    let Ok(Ok(proxy)) = timeout(Duration::from_secs(5), Screencast::new()).await else {
        return;
    };
    if permit.revoked() {
        return;
    }
    let Ok(Ok(session)) = timeout(Duration::from_secs(5), proxy.create_session()).await else {
        return;
    };
    if let Ok(Ok(closed)) = timeout(Duration::from_secs(5), session.receive_closed()).await {
        futures_util::pin_mut!(closed);
        let select = async {
            let mut types =
                proxy.available_source_types().await? & (SourceType::Monitor | SourceType::Window);
            if permit.system {
                types &= SourceType::Monitor;
            } else if window {
                types &= SourceType::Window;
            }
            if types.is_empty() {
                return Ok::<_, ashpd::Error>(None);
            }
            let mode = if proxy
                .available_cursor_modes()
                .await?
                .contains(CursorMode::Embedded)
            {
                CursorMode::Embedded
            } else {
                CursorMode::Hidden
            };
            proxy
                .select_sources(&session, mode, types, false, None, PersistMode::DoNot)
                .await?
                .response()?;
            let result = proxy.start(&session, None).await?.response()?;
            let [source] = result.streams() else {
                return Ok::<_, ashpd::Error>(None);
            };
            if window
                && source
                    .source_type()
                    .is_some_and(|kind| kind != SourceType::Window)
                || permit.system && source.source_type() != Some(SourceType::Monitor)
            {
                return Ok(None);
            }
            let fd = proxy.open_pipe_wire_remote(&session).await?;
            Ok(Some((fd, source.pipe_wire_node_id())))
        };
        tokio::select! {
            biased;
            _=stop.changed()=>{}
            _=closed.next()=>{}
            result=timeout(Duration::from_secs(90),select)=>{
                if let Ok(Ok(Some((fd,node))))=result {
                gst.stdin(Stdio::from(fd)).args(["pipewiresrc","fd=0",&format!("path={node}"),"do-timestamp=true"]);
                if let Ok(pipe)=stream(gst,permit,shape) && tx.send(pipe).is_ok(){
                    tokio::select!{ _=stop.changed()=>{}, _=closed.next()=>{} }
                }
            }
            }
        }
    }
    permit.stop();
    let _ = timeout(Duration::from_secs(3), session.close()).await;
}

#[test]
#[ignore = "Linux CI uses generated video, no display or portal access"]
fn synthetic_video_pipewire_conversion() {
    let mut gst = producer().unwrap();
    gst.args(["videotestsrc", "pattern=red", "is-live=true"]);
    let permit = Arc::new(Permit::default());
    let shape = shape(profile::preset(Source::Screen, 1));
    assert_eq!(shape, (1280, 720, 15));
    let mut pipe = stream(gst, &permit, shape).unwrap();
    let mut picture = vec![0; capture::i420_size(1280, 720)];
    pipe.read_exact(&mut picture).unwrap();
    // Red in BT.601 studio range: Y 81, V 240; BT.709 would give Y 63.
    let y = picture[360 * 1280 + 640];
    let v = picture[1280 * 720 + 640 * 360 + 180 * 640 + 320];
    assert!((70..95).contains(&y) && v > 200, "Y {y}, V {v}");
    permit.stop();
    assert!(permit.children.lock().unwrap().producer.is_none());
}
