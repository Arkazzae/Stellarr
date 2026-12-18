// What each way of playing a voice does to its pitch in the first seconds,
// on this machine's own output device.
//
//   node bench/voice/join/output.mjs [--runs 3] [--seconds 12]
//        [--modes element,context,raw] [--output-buffer frames] [--level 0.001]
//
// Each run plays a steady 1 kHz tone, starting the moment its output starts,
// and records the tab's own sound:
//   element  Web Audio into a MediaStreamAudioDestinationNode, played by an
//            <audio>: the compatibility path
//   context  the same tone into the context's own destination, as in the mixer
//   raw      the tone over a peer connection, its remote track on an <audio>:
//            the app's fallback
// It prints the pitch of every 250 ms in cents. Runs repeat in one page, as a
// listener's tab plays one voice after another. Chrome's stand-in for a
// missing output device keeps perfect time, so this says something only on a
// machine with real speakers or headphones. --output-buffer sets the device's
// buffer (480 frames is the 10 ms of Windows' shared mode). The tone is quiet
// at the default level.
import { createServer } from "node:http";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const { launch, sleep } = await import(pathToFileURL(resolve(import.meta.dirname, "..", "..", "cdp.mjs")).href);

const RATE = 48_000;
const TONE = 1000;
const STEP_MS = 250;

function parseArgs(argv) {
  const options = { runs: 3, seconds: 12, modes: ["element", "context", "raw"], outputBuffer: null, level: 0.001 };
  for (let index = 0; index < argv.length; index += 2) {
    const [flag, value] = [argv[index], argv[index + 1]];
    if (value === undefined) throw new Error(`No value for ${flag}`);
    if (flag === "--modes") options.modes = value.split(",");
    else if (flag === "--output-buffer") options.outputBuffer = Number(value);
    else if (["--runs", "--seconds", "--level"].includes(flag)) options[flag.slice(2)] = Number(value);
    else throw new Error(`Unknown option ${flag}`);
  }
  return options;
}

const PAGE = `<!doctype html><meta charset="utf-8"><title>output</title><body><script>
const RECORDER = "class R extends AudioWorkletProcessor{process(i){const c=i[0]&&i[0][0];this.port.postMessage(c?c.slice():new Float32Array(128));return true}}registerProcessor('r',R)";

window.capture = async () => {
  window.tab = await navigator.mediaDevices.getDisplayMedia({
    video: { frameRate: 1, width: 64, height: 64 },
    audio: { echoCancellation: false, noiseSuppression: false, autoGainControl: false },
    preferCurrentTab: true,
  });
};

function tone(context, level) {
  const oscillator = new OscillatorNode(context, { frequency: ${TONE} });
  const gain = new GainNode(context, { gain: level });
  oscillator.connect(gain);
  oscillator.start();
  return gain;
}

async function remoteTone(level) {
  const context = new AudioContext({ sampleRate: ${RATE} });
  const destination = context.createMediaStreamDestination();
  tone(context, level).connect(destination);
  const [a, b] = [new RTCPeerConnection(), new RTCPeerConnection()];
  a.onicecandidate = (event) => event.candidate && b.addIceCandidate(event.candidate);
  b.onicecandidate = (event) => event.candidate && a.addIceCandidate(event.candidate);
  a.addTrack(destination.stream.getAudioTracks()[0], destination.stream);
  const arrived = new Promise((done) => (b.ontrack = (event) => done(event.track)));
  await a.setLocalDescription();
  await b.setRemoteDescription(a.localDescription);
  await b.setLocalDescription();
  await a.setRemoteDescription(b.localDescription);
  const track = await arrived;
  return { stream: new MediaStream([track]), close: () => { a.close(); b.close(); return context.close(); } };
}

function play(stream, muted = false) {
  const element = document.createElement("audio");
  element.muted = muted;
  document.body.append(element);
  element.srcObject = stream;
  element.play().catch(() => undefined);
  return element;
}

window.run = async (mode, seconds, level) => {
  const recorder = new AudioContext({ sampleRate: ${RATE} });
  await recorder.audioWorklet.addModule(URL.createObjectURL(new Blob([RECORDER], { type: "text/javascript" })));
  const node = new AudioWorkletNode(recorder, "r", { channelCount: 1, channelCountMode: "explicit" });
  recorder.createMediaStreamSource(window.tab).connect(node).connect(new GainNode(recorder, { gain: 0 })).connect(recorder.destination);
  const blocks = [];
  node.port.onmessage = (event) => blocks.push(event.data);

  const context = new AudioContext({ sampleRate: ${RATE}, latencyHint: "interactive" });
  await context.resume();
  let remote = null;
  if (mode === "element") {
    const destination = context.createMediaStreamDestination();
    tone(context, level).connect(destination);
    play(destination.stream);
  } else if (mode === "context") {
    tone(context, level).connect(context.destination);
  } else {
    remote = await remoteTone(level);
    play(remote.stream);
  }
  await new Promise((done) => setTimeout(done, seconds * 1000));

  node.port.onmessage = null;
  await remote?.close();
  await context.close();
  await recorder.close();
  for (const element of document.querySelectorAll("audio")) element.remove();
  const samples = new Float32Array(blocks.length * 128);
  blocks.forEach((block, i) => samples.set(block, i * 128));
  let text = "";
  const bytes = new Uint8Array(samples.buffer);
  for (let i = 0; i < bytes.length; i += 0x8000) text += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
  return btoa(text);
};
</script>`;

/** Pitch of a steady tone per 50 ms from upward zero crossings; null where it is silent. */
function windows(samples) {
  const size = RATE / 20;
  const out = [];
  for (let start = 0; start + size <= samples.length; start += size) {
    let energy = 0;
    let first = null;
    let last = null;
    let count = 0;
    for (let i = start; i < start + size; i += 1) {
      energy += samples[i] * samples[i];
      if (i === start || !(samples[i - 1] < 0 && samples[i] >= 0)) continue;
      const at = i - 1 + -samples[i - 1] / (samples[i] - samples[i - 1]);
      first ??= at;
      last = at;
      count += 1;
    }
    const loud = Math.sqrt(energy / size) > 1e-5;
    out.push(loud && count > 2 ? 1200 * Math.log2(((count - 1) * RATE) / (last - first) / TONE) : null);
  }
  return out;
}

/** The median of each 250 ms from the first sound on. A glitch moves one window, not the median. */
function steps(cents) {
  const first = cents.findIndex((c) => c !== null);
  if (first < 0) return [];
  const per = STEP_MS / 50;
  const out = [];
  for (let i = first; i + per <= cents.length; i += per) {
    const values = cents.slice(i, i + per).filter((c) => c !== null).sort((a, b) => a - b);
    out.push(values.length ? values[Math.floor(values.length / 2)] : null);
  }
  return out;
}

const options = parseArgs(process.argv.slice(2));
const server = createServer((request, response) => {
  response.setHeader("content-type", "text/html");
  response.end(PAGE);
});
await new Promise((done) => server.listen(0, "127.0.0.1", done));
const flags = ["--autoplay-policy=no-user-gesture-required", "--auto-accept-this-tab-capture"];
if (options.outputBuffer) flags.push(`--audio-buffer-size=${options.outputBuffer}`);
const browser = await launch({ headless: true, audible: true, flags });
const evaluate = async (page, expression) => {
  const result = await page.cmd("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true, userGesture: true });
  if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description ?? result.exceptionDetails.text);
  return result.result.value;
};
try {
  const page = await browser.newPage();
  await page.goto(`http://localhost:${server.address().port}/`);
  await evaluate(page, "capture()");
  console.log(`pitch of the tab's sound per ${STEP_MS} ms, in cents, from its first sound on`);
  for (let run = 1; run <= options.runs; run += 1) {
    for (const mode of options.modes) {
      const encoded = await evaluate(page, `run(${JSON.stringify(mode)}, ${options.seconds}, ${options.level})`);
      const bytes = Buffer.from(encoded, "base64");
      const series = steps(windows(new Float32Array(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength))));
      const off = series.filter((c) => c !== null && Math.abs(c) >= 50).length;
      const shown = series.map((c) => (c === null ? "." : c.toFixed(0))).join(" ");
      console.log(`${run} ${mode.padEnd(7)} ${((off * STEP_MS) / 1000).toFixed(2)} s off by 50 c or more: ${shown}`);
      await sleep(500);
    }
  }
} finally {
  await browser.close();
  server.close();
}
