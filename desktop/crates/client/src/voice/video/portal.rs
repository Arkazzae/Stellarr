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

fn stream(
    mut gst: Command,
    permit: &Permit,
    quality: u8,
    tx: SyncSender<Vec<u8>>,
) -> ResultWire<()> {
    let (width, height, fps, _) = preset(quality);
    gst.args(["!", "videoconvert","!", "videoscale", "add-borders=true", "!", "videorate", "!",
        &format!("video/x-raw,format=I420,width={width},height={height},pixel-aspect-ratio=1/1,framerate={fps}/1"),
        "!","fdsink","fd=1","sync=false"]);
    let mut ffmpeg = command()?;
    let (pipe, _) = permit.launch(gst, true)?;
    ffmpeg.stdin(Stdio::from(pipe)).args([
        "-f",
        "rawvideo",
        "-pix_fmt",
        "yuv420p",
        "-video_size",
        &format!("{width}x{height}"),
        "-framerate",
        fps,
        "-i",
        "pipe:0",
    ]);
    Capture::encode_to(ffmpeg, permit, quality, tx)
}

pub(super) fn choose(permit: Arc<Permit>, quality: u8) -> ResultWire<Capture> {
    let gst = producer()?;
    // Without FFmpeg the share fails now, before the portal asks. Found
    // missing after the choice, the portal's end would revoke the share
    // unreported and its tile would wait for a picture forever.
    command()?;
    let (capture, tx) = Capture::pipe(permit.clone(), 110);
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
                rt.block_on(session(gst, &guard.0, quality, tx));
            }
        })
        .map_err(|_| ERROR)?;
    Ok(capture)
}

async fn session(mut gst: Command, permit: &Permit, quality: u8, tx: SyncSender<Vec<u8>>) {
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
            if permit.system && source.source_type() != Some(SourceType::Monitor) {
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
                if stream(gst,permit,quality,tx).is_ok(){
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
    let (mut capture, tx) = Capture::pipe(permit.clone(), 8);
    stream(gst, &permit, 2, tx).unwrap();
    let frame = capture.frames.recv_timeout(Duration::from_secs(8)).unwrap();
    assert_eq!(frame[0] & 1, 0);
    assert_eq!(&frame[6..10], &[128, 2, 104, 1]); // VP8 keyframe, 640x360.
    permit.stop();
    assert!(capture.packet(false).is_err());
    let children = permit.children.lock().unwrap();
    assert!(children.codec.is_none() && children.producer.is_none());
}
