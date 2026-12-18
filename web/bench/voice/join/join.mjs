// What a voice sounds like from the moment its sender joins a call: its pitch,
// its timbre, its tempo and how long it takes to arrive, at every stage from
// the sender's microphone to what the listener's tab plays.
//
//   node bench/voice/join/join.mjs --origin http://localhost:4300 [--out result.json]
//        [--scenarios at-once,late,raw,together,rejoin] [--level -30] [--volume 100]
//        [--seconds 12] [--clean] [--suppression browser|speex|rnnoise|gtcrn|off]
//        [--speech] [--wav folder] [--muted] [--container name]
//        [--setting name=value ...] [--output-buffer frames]
//
// Olga (the listener) is in the voice channel first; Greg (the newcomer)
// joins while she is there. Each microphone is a WAV file of a quiet room and
// a voiced sound in syllables, 180 ms on and 70 ms off: twenty harmonics of
// 200 Hz for Greg, of 120 Hz for Olga. The fifth harmonic gives the pitch to
// a fraction of a cent; the low harmonics against the high ones give the
// timbre, which a suppressor that has not learnt the room yet would tilt; a
// change of tempo alone, the jitter buffer stretching or squeezing time,
// moves only the pauses.
//
// Scenarios:
//   at-once   Greg starts 0.3 s after his microphone opens
//   late      Greg starts 5 s after that (the control)
//   raw       as at-once, with Olga's browser refusing Web Audio for remote
//             tracks, so that she plays them through a plain <audio>
//   together  both join at the same moment
//   rejoin    as at-once, then Greg hangs up and joins again, twice: Olga's
//             tab has played him before, as a listener's usually has
//
// Taps, in each browser:
//   mic     the microphone track getUserMedia returned
//   sent    the track given to the RTCRtpSender, when it is not the mic's
//   track   a remote track as decoded
//   sink    only on the fallback paths: the hidden audible <audio>'s input
//           (the strip's output, or the raw stream)
//   heard   what the tab plays, captured from the tab itself
// and the receivers' jitter buffer counters every 100 ms.
//
// --clean turns off suppression, the gate and automatic volume for both, so
// that the sound reaches the encoder as it was recorded; --suppression picks
// the suppressor for both, and --setting any other saved voice setting for
// both (echoCancellation=false, say). --speech gives Greg the fixtures' synthetic speech
// instead (nothing to measure the pitch of; for listening), and --wav writes
// every tap of every scenario to a folder. --volume sets both people's output
// volume (percent), for a run on a machine whose speakers someone can hear;
// the level does not change what is measured. --muted plays into Chrome's
// stand-in for an output device instead of the real one; --output-buffer sets
// the real one's buffer (480 frames is the 10 ms of Windows' shared mode). The instance's first
// account founds it with the setup code, as in call.mjs.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

import * as app from "../call/app.mjs";
import { report, summarize, VOICES } from "./analysis.mjs";

const here = import.meta.dirname;
const { findChromium, launch, sleep } = await import(pathToFileURL(resolve(here, "..", "..", "cdp.mjs")).href);
const { encodeWav } = await import(pathToFileURL(resolve(here, "..", "wav.ts")).href);

const RATE = 48_000;
const SCENARIOS = ["at-once", "late", "raw", "together", "rejoin"];
const REJOINS = 2;

function parseArgs(argv) {
  const options = {
    origin: "http://localhost:4300",
    out: null,
    container: "stellarr-voice-call",
    scenarios: SCENARIOS,
    level: -30,
    volume: 100,
    seconds: 12,
    clean: false,
    muted: false,
    suppression: null,
    speech: false,
    wav: null,
    settings: {},
    outputBuffer: null,
  };
  for (let index = 0; index < argv.length; index += 1) {
    const flag = argv[index];
    if (flag === "--clean" || flag === "--muted" || flag === "--speech") {
      options[flag.slice(2)] = true;
      continue;
    }
    const value = argv[index + 1];
    if (value === undefined) throw new Error(`No value for ${flag}`);
    index += 1;
    if (flag === "--origin") options.origin = value.replace(/\/$/, "");
    else if (flag === "--out") options.out = resolve(value);
    else if (flag === "--container") options.container = value;
    else if (flag === "--scenarios") options.scenarios = value.split(",");
    else if (flag === "--suppression") options.suppression = value;
    else if (flag === "--wav") options.wav = resolve(value);
    else if (flag === "--setting") {
      const [name, text] = value.split("=");
      options.settings[name] = text === "true" ? true : text === "false" ? false : Number.isNaN(Number(text)) ? text : Number(text);
    }
    else if (flag === "--output-buffer") options.outputBuffer = Number(value);
    else if (["--level", "--volume", "--seconds"].includes(flag)) options[flag.slice(2)] = Number(value);
    else throw new Error(`Unknown option ${flag}`);
  }
  for (const name of options.scenarios) if (!SCENARIOS.includes(name)) throw new Error(`Unknown scenario ${name}`);
  return options;
}

/** A quiet room: noise at -60 dBFS, the same every run. */
function room(samples) {
  let seed = 0x5eed;
  for (let i = 0; i < samples.length; i += 1) {
    seed = (seed * 1664525 + 1013904223) >>> 0;
    samples[i] += 0.001 * (seed / 2 ** 31 - 1);
  }
}

/**
 * A microphone file: the room, and from `lead` seconds on a voiced sound in
 * syllables (20 harmonics of `f0` falling as 1/k, 180 ms on and 70 ms off with
 * 5 ms ramps), peaking near `level` dBFS. Or `voice` itself from `lead` on.
 * 40 s long; Chrome plays it in a loop.
 */
function microphoneFile(path, { f0, level, lead, voice = null }) {
  const samples = new Float32Array(40 * RATE);
  room(samples);
  const start = Math.round(lead * RATE);
  if (voice) {
    for (let i = start, k = 0; i < samples.length; i += 1, k = (k + 1) % voice.length) samples[i] += voice[k];
  } else {
    const amplitude = 10 ** (level / 20) / 3.6;
    const on = 0.18 * RATE;
    const ramp = 0.005 * RATE;
    for (let i = start; i < samples.length; i += 1) {
      const t = i - start;
      const inSyllable = t % (RATE / 4);
      if (inSyllable >= on) continue;
      const edge = Math.min(inSyllable, on - inSyllable) / ramp;
      const envelope = edge >= 1 ? 1 : 0.5 - 0.5 * Math.cos(Math.PI * edge);
      let sum = 0;
      for (let k = 1; k <= 20; k += 1) sum += Math.sin((2 * Math.PI * k * f0 * t) / RATE) / k;
      samples[i] += amplitude * envelope * sum;
    }
  }
  writeFileSync(path, encodeWav(samples, RATE));
  return path;
}

/** The fixtures' synthetic speech, which runs through Vite's module runner. */
async function fixtureSpeech() {
  const { runnerImport } = await import("vite");
  const config = { configFile: false, logLevel: "error" };
  const { module: fixtures } = await runnerImport(resolve(here, "..", "fixtures.ts"), config);
  return fixtures.buildFixture(fixtures.fixtureByName("speech"));
}

// Recorded in every document before the app runs. Each tap feeds a worklet in
// a context of its own, which posts every 128-sample block with the time it
// arrived. The app's own sounds (the join chime) are silenced so that the tab
// plays nothing but voices.
const HOOK = `(() => {
  if (window !== window.top) return;
  const now = () => performance.timeOrigin + performance.now();
  const probe = (window.__probe = { pcs: [], events: [], taps: {}, stats: [], remote: new WeakSet(), tapped: new WeakSet(), forceRaw: false });
  probe.note = (type, detail = null) => probe.events.push([now(), type, detail]);
  const SOURCE = "class R extends AudioWorkletProcessor{process(i){const c=i[0]&&i[0][0];this.port.postMessage(c?c.slice():null);return true}}registerProcessor('r',R)";
  let recorder = null;
  const ready = (async () => {
    recorder = new AudioContext({ sampleRate: 48000 });
    await recorder.audioWorklet.addModule(URL.createObjectURL(new Blob([SOURCE], { type: "text/javascript" })));
    if (recorder.state !== "running") await recorder.resume();
  })();
  probe.tap = (name, track) => {
    if (probe.tapped.has(track)) {
      probe.note("same track", name);
      return;
    }
    probe.tapped.add(track);
    let key = name;
    for (let n = 2; probe.taps[key]; n += 1) key = name + n;
    const tap = (probe.taps[key] = { chunks: [] });
    probe.note("tap", key);
    ready.then(() => {
      const source = recorder.createMediaStreamSource(new MediaStream([track]));
      const node = new AudioWorkletNode(recorder, "r", { channelCount: 1, channelCountMode: "explicit" });
      const mute = recorder.createGain();
      mute.gain.value = 0;
      source.connect(node).connect(mute).connect(recorder.destination);
      node.port.onmessage = (event) => tap.chunks.push([now(), event.data]);
    });
  };

  const getUserMedia = navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices);
  navigator.mediaDevices.getUserMedia = async (constraints) => {
    const stream = await getUserMedia(constraints);
    for (const track of stream.getAudioTracks()) probe.tap("mic", track);
    return stream;
  };
  const addTransceiver = RTCPeerConnection.prototype.addTransceiver;
  RTCPeerConnection.prototype.addTransceiver = function (trackOrKind, init) {
    if (typeof trackOrKind !== "string" && trackOrKind.kind === "audio") probe.tap("sent", trackOrKind);
    return addTransceiver.call(this, trackOrKind, init);
  };
  const replaceTrack = RTCRtpSender.prototype.replaceTrack;
  RTCRtpSender.prototype.replaceTrack = function (track) {
    if (track && track.kind === "audio") probe.tap("sent", track);
    return replaceTrack.call(this, track);
  };
  const Native = window.RTCPeerConnection;
  window.RTCPeerConnection = new Proxy(Native, {
    construct(target, args) {
      const pc = new target(...args);
      probe.pcs.push(pc);
      pc.addEventListener("track", (event) => {
        if (event.track.kind !== "audio") return;
        probe.remote.add(event.track);
        probe.note("track", event.track.id);
        probe.tap("track", event.track);
      });
      return pc;
    },
  });
  const createSource = AudioContext.prototype.createMediaStreamSource;
  AudioContext.prototype.createMediaStreamSource = function (stream) {
    if (probe.forceRaw && this !== recorder && stream.getAudioTracks().some((t) => probe.remote.has(t))) {
      throw new DOMException("Web Audio refused for remote tracks by the bench", "NotSupportedError");
    }
    return createSource.call(this, stream);
  };
  const voiceSink = (element) => Boolean(element.closest && element.closest("[data-stellarr-voice-audio]"));
  const srcObject = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, "srcObject");
  Object.defineProperty(HTMLMediaElement.prototype, "srcObject", {
    configurable: true,
    enumerable: srcObject.enumerable,
    get() { return srcObject.get.call(this); },
    set(value) {
      srcObject.set.call(this, value);
      if (!(value instanceof MediaStream) || !voiceSink(this) || value.getAudioTracks().length === 0) return;
      probe.note(this.muted ? "decoder" : "sink", value.id);
      if (!this.muted) probe.tap("sink", value.getAudioTracks()[0]);
    },
  });
  const play = HTMLMediaElement.prototype.play;
  HTMLMediaElement.prototype.play = function () {
    if (!this.srcObject && !voiceSink(this)) this.muted = true;
    const started = now();
    const result = play.call(this);
    if (this.srcObject && voiceSink(this) && !this.muted) {
      result.then(() => probe.note("played", now() - started), (error) => probe.note("play refused", String(error)));
    }
    return result;
  };

  probe.tabCapture = async () => {
    const stream = await navigator.mediaDevices.getDisplayMedia({
      video: { frameRate: 1, width: 64, height: 64 },
      audio: { echoCancellation: false, noiseSuppression: false, autoGainControl: false },
      preferCurrentTab: true,
    });
    probe.tap("heard", stream.getAudioTracks()[0]);
    return stream.getAudioTracks().length;
  };

  const FIELDS = ["packetsReceived", "packetsSent", "jitterBufferDelay", "jitterBufferTargetDelay", "jitterBufferMinimumDelay",
    "jitterBufferEmittedCount", "removedSamplesForAcceleration", "insertedSamplesForDeceleration", "concealedSamples",
    "silentConcealedSamples", "totalSamplesReceived", "fecPacketsReceived", "packetsLost", "jitter", "mid", "ssrc"];
  let poller = null;
  probe.start = () => {
    for (const tap of Object.values(probe.taps)) tap.chunks.length = 0;
    probe.events.length = 0;
    probe.stats.length = 0;
    probe.note("start");
    poller = setInterval(async () => {
      const at = now();
      const rows = [];
      for (const pc of probe.pcs) {
        if (pc.connectionState === "closed") continue;
        (await pc.getStats()).forEach((s) => {
          if ((s.type !== "inbound-rtp" && s.type !== "outbound-rtp") || s.kind !== "audio") return;
          const row = { type: s.type };
          for (const field of FIELDS) if (s[field] !== undefined) row[field] = s[field];
          rows.push(row);
        });
      }
      probe.stats.push([at, rows]);
    }, 100);
  };
  probe.collect = () => {
    clearInterval(poller);
    const taps = {};
    for (const [name, { chunks }] of Object.entries(probe.taps)) {
      const samples = new Float32Array(chunks.length * 128);
      chunks.forEach(([, data], i) => data && samples.set(data, i * 128));
      const bytes = new Uint8Array(samples.buffer);
      let text = "";
      for (let i = 0; i < bytes.length; i += 0x8000) text += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
      taps[name] = { samples: btoa(text), arrivals: chunks.map(([at]) => at) };
    }
    return { taps, events: probe.events, stats: probe.stats };
  };
})()`;

/** Every tap of both sides as 16-bit WAV files under `folder`, for listening. */
function writeTaps(raw, folder) {
  mkdirSync(folder, { recursive: true });
  for (const who of ["owner", "guest"]) {
    for (const [name, tap] of Object.entries(raw[who].taps)) {
      const bytes = Buffer.from(tap.samples, "base64");
      const samples = new Float32Array(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength));
      writeFileSync(join(folder, `${who === "owner" ? "olga" : "greg"}-${name}.wav`), encodeWav(samples, RATE));
    }
  }
}

const people = {
  owner: { username: "olga", display: "Olga Owner" },
  guest: { username: "greg", display: "Greg Guest" },
};

async function open(who, microphone, options) {
  process.env.STELLARR_CALL_MICROPHONE = microphone;
  const flags = options.outputBuffer ? [`--audio-buffer-size=${options.outputBuffer}`] : [];
  const browser = await launch({ headless: true, audible: !options.muted, width: 1280, height: 860, flags });
  const page = await browser.newPage();
  await page.cmd("Page.addScriptToEvaluateOnNewDocument", { source: HOOK });
  await page.goto(`${options.origin}/login`);
  return { browser, page };
}

const inPage = (page, expression) =>
  page.cmd("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true, userGesture: true }).then((r) => {
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  });

async function enterLounge(page) {
  await inPage(page, `window.__probe.note("join")`);
  if (!(await app.joinLounge(page))) throw new Error("no voice channel to join");
}

async function hangUp(page) {
  await inPage(page, `window.__probe.note("leave")`);
  if (!(await app.leaveVoice(page))) throw new Error("no call to hang up");
}

/** One scenario from fresh browsers: both people, both directions. */
async function scenario(name, files, options) {
  const run = { owner: await open("owner", files.owner, options), guest: await open("guest", files[name === "late" ? "guestLate" : "guest"], options) };
  try {
    for (const who of ["owner", "guest"]) {
      await app.signIn(run[who].page, options.origin, people[who], { inviteCode: options.invite, container: options.container });
      if (who === "owner" && options.invite === undefined) options.invite = await app.inviteCode(run.owner.page);
    }
    const settings = {
      outputVolume: options.volume,
      noiseSuppression: options.suppression ?? "browser",
      inputGate: true,
      autoGainControl: true,
      echoCancellation: true,
      ...(options.clean ? { noiseSuppression: "off", inputGate: false, autoGainControl: false, echoCancellation: false } : {}),
      ...options.settings,
    };
    for (const who of ["owner", "guest"]) await app.saveVoiceSettings(run[who].page, options.origin, settings);
    for (const who of ["owner", "guest"]) {
      if ((await inPage(run[who].page, "window.__probe.tabCapture()")) !== 1) throw new Error(`${who}: no tab capture`);
    }
    if (name === "raw") await inPage(run.owner.page, "window.__probe.forceRaw = true");

    if (name !== "together") {
      await enterLounge(run.owner.page);
      await sleep(6000);
    }
    for (const who of ["owner", "guest"]) await inPage(run[who].page, "window.__probe.start()");
    await sleep(300);
    if (name === "together") await Promise.all([enterLounge(run.owner.page), enterLounge(run.guest.page)]);
    else await enterLounge(run.guest.page);
    await sleep(options.seconds * 1000);
    for (let n = 0; name === "rejoin" && n < REJOINS; n += 1) {
      await hangUp(run.guest.page);
      await sleep(2000);
      await enterLounge(run.guest.page);
      await sleep(options.seconds * 1000);
    }
    const result = {};
    for (const who of ["owner", "guest"]) {
      result[who] = await inPage(run[who].page, "window.__probe.collect()");
      result[who].settings = await app.voiceSettings(run[who].page);
    }
    return result;
  } finally {
    for (const who of ["owner", "guest"]) await run[who].browser.close().catch(() => undefined);
  }
}

const options = parseArgs(process.argv.slice(2));
const work = mkdtempSync(join(tmpdir(), "stellarr-voice-join-"));
const results = { origin: options.origin, at: new Date().toISOString(), options: { ...options, out: undefined }, scenarios: {} };
let failed = false;
try {
  const speech = options.speech ? await fixtureSpeech() : null;
  const guest = (lead) => ({ f0: VOICES.guest, level: options.level, lead, voice: speech });
  const files = {
    owner: microphoneFile(join(work, "owner.wav"), { f0: VOICES.owner, level: options.level, lead: 0.3 }),
    guest: microphoneFile(join(work, "guest.wav"), guest(0.3)),
    guestLate: microphoneFile(join(work, "guest-late.wav"), guest(5)),
  };
  // chrome.sh adds the flags a call needs to whichever Chrome cdp.mjs finds.
  process.env.STELLARR_CALL_CHROME = findChromium();
  process.env.STELLARR_CHROMIUM = join(here, "..", "call", "chrome.sh");
  for (const name of options.scenarios) {
    console.log(`== ${name}`);
    const raw = await scenario(name, files, options);
    const summary = summarize(raw, VOICES, { guestVoice: !options.speech });
    results.scenarios[name] = { summary, settings: { owner: raw.owner.settings, guest: raw.guest.settings } };
    if (options.wav) writeTaps(raw, join(options.wav, name));
    console.log(report(summary));
  }
} catch (error) {
  failed = true;
  results.error = String(error?.stack ?? error);
  console.log(results.error);
} finally {
  rmSync(work, { recursive: true, force: true });
}
if (options.out) writeFileSync(options.out, `${JSON.stringify(results, null, 1)}\n`);
process.exit(failed ? 1 : 0);
