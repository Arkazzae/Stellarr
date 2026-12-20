// Disposable WebRTC peer for voice::peer::browser. No device or network permissions.
import { createInterface } from 'node:readline';
import { chromium } from '../../media/smoke/node_modules/playwright-core/index.mjs';

const browser = await chromium.launch({
  executablePath: process.env.STELLARR_SMOKE_BROWSER,
  args: ['--allow-loopback-in-peer-connection', '--disable-background-networking'],
});
try {
  const page = await browser.newPage();
  await page.route('**/*', route => route.abort());
  await page.exposeFunction('signal', frame => console.log(JSON.stringify(frame)));
  await page.evaluate(async () => {
    const pc = new RTCPeerConnection({ iceServers: [], bundlePolicy: 'max-bundle' });
    const tracks = {};
    let screen;
    for (const [source, color] of [['camera','#ff0000'],['screen','#00ff00']]) {
      const canvas = document.createElement('canvas');
      canvas.width = 320; canvas.height = 180;
      const ctx = canvas.getContext('2d');
      ctx.fillStyle = color;
      const draw = () => ctx.fillRect(0,0,320,180);
      draw();
      setInterval(draw, 80);
      const stream = canvas.captureStream(12);
      tracks[source+'StreamId'] = stream.id;
      const t = pc.addTransceiver(stream.getVideoTracks()[0], {direction:'sendonly', streams:[stream]});
      if (source==='screen') screen=t.sender;
      t.setCodecPreferences(RTCRtpSender.getCapabilities('video').codecs.filter(c => c.mimeType === 'video/VP8'));
    }
    pc.ontrack = async event => {
      const video = document.createElement('video');
      video.muted = true;
      video.srcObject = new MediaStream([event.track]);
      document.body.append(video);
      await video.play();
      video.requestVideoFrameCallback(() => {
        const c = document.createElement('canvas').getContext('2d');
        c.drawImage(video,0,0,64,64);
        const pixels = c.getImageData(0,0,64,64).data;
        if (pixels.some((v,i) => i%4!==3 && v>150)) signal({kind:'render',mid:event.transceiver.mid});
      });
    };
    window.accept = async ({kind,payload:p}) => {
      if (kind==='stopScreen') { screen.track.stop(); await screen.replaceTrack(null); return; }
      if (kind==='offer' || kind==='tracks') {
        await signal({kind:'subscriptions', mids:p.tracks.filter(t=>t.kind==='video').map(t=>t.mid)});
      }
      if (kind==='offer' || kind==='answer') await pc.setRemoteDescription({type:kind,sdp:p.sdp});
      if (kind==='offer') {
        await pc.setLocalDescription(await pc.createAnswer());
        await signal({kind:'answer',sdp:pc.localDescription.sdp,negotiationId:p.negotiationId});
      }
    };
    await pc.setLocalDescription(await pc.createOffer());
    await signal({kind:'offer',sdp:pc.localDescription.sdp,tracks});
  });
  for await (const line of createInterface({input:process.stdin})) {
    await page.evaluate(frame => window.accept(frame), JSON.parse(line));
  }
} finally {
  await browser.close();
}
