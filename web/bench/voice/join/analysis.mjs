// Pitch, timbre, tempo and arrival of a known voiced sound at each tap of
// join.mjs.
//
// The sound is twenty harmonics of a fundamental f0. Each harmonic is
// demodulated in blocks of exactly one period of f0, which puts a null on
// every other harmonic. The phase step of the fifth harmonic between
// neighbouring blocks gives the pitch to a fraction of a cent. On its own that
// step is ambiguous from a tenth off (exactly where a resampler that runs 10 %
// fast lands), so the first harmonic's step, good to half the fundamental,
// picks which turn of the fifth's is meant. Away from the true pitch the
// blocks no longer null the other harmonics, so a large error reads off by up
// to a tenth: 10 % fast reads about +150 c (not +165), 10 % slow about -202 c
// (not -182). The level of
// the first two harmonics against the tenth and fifteenth gives the tilt of
// the spectrum, the timbre. Blocks well below the sound's usual level are the
// pauses between syllables (or silence): a pause's centre is a tempo marker,
// 250 ms apart at the sender. Blocks next to a pause are left out of the
// pitch, since a ramp moves the phase.

const RATE = 48_000;
/** Fundamentals of the two microphone files; both divide 48 000. */
export const VOICES = { owner: 120, guest: 200 };
const PITCH_HARMONIC = 5;
const LOW = [1, 2];
const HIGH = [10, 15];
const HARMONICS = [...LOW, PITCH_HARMONIC, ...HIGH];
const WINDOW_MS = 50;
const MARKER_SAMPLES = RATE / 4;
/** A window counts against the bar when its pitch is off by this much. */
export const AUDIBLE_CENTS = 50;

const cents = (ratio) => 1200 * Math.log2(ratio);
const db = (value) => 20 * Math.log10(Math.max(value, 1e-9));
const median = (values) => {
  const sorted = values.filter((v) => v !== null && Number.isFinite(v)).sort((a, b) => a - b);
  return sorted.length ? sorted[Math.floor(sorted.length / 2)] : null;
};

export function decodeSamples(base64) {
  const bytes = Buffer.from(base64, "base64");
  return new Float32Array(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength));
}

/**
 * Wall-clock time of the tap's first sample. Each block is posted after it
 * was rendered, so the earliest arrival less the block's position is the
 * closest bound.
 */
function firstSampleTime(arrivals) {
  let best = Infinity;
  arrivals.forEach((at, i) => {
    best = Math.min(best, at - (i * 128 * 1000) / RATE);
  });
  return best;
}

/** Magnitude and phase of harmonic `h` of `f0` in each period-long block. */
function demodulate(samples, f0, h) {
  const block = RATE / f0;
  const blocks = Math.floor(samples.length / block);
  const cos = new Float64Array(block);
  const sin = new Float64Array(block);
  for (let k = 0; k < block; k += 1) {
    cos[k] = Math.cos((2 * Math.PI * h * k) / block);
    sin[k] = Math.sin((2 * Math.PI * h * k) / block);
  }
  const magnitude = new Float64Array(blocks);
  const phase = new Float64Array(blocks);
  for (let b = 0; b < blocks; b += 1) {
    let re = 0;
    let im = 0;
    for (let k = 0; k < block; k += 1) {
      const v = samples[b * block + k];
      re += v * cos[k];
      im -= v * sin[k];
    }
    magnitude[b] = (2 * Math.hypot(re, im)) / block;
    phase[b] = Math.atan2(im, re);
  }
  return { magnitude, phase, blocks, block };
}

/**
 * Per 50 ms window from the first block that carries the sound: pitch in
 * cents, the level of the pitch harmonic in dB, and the tilt (low minus high
 * harmonics, dB). Then tempo markers. Times are wall-clock ms.
 */
export function analyseTap({ samples, arrivals }, f0) {
  const signal = typeof samples === "string" ? decodeSamples(samples) : samples;
  const start = firstSampleTime(arrivals);
  const bands = Object.fromEntries(HARMONICS.map((h) => [h, demodulate(signal, f0, h)]));
  const { magnitude, phase, blocks, block } = bands[PITCH_HARMONIC];
  const coarse = bands[1].phase;
  const wrap = (step) => step - 2 * Math.PI * Math.round(step / (2 * Math.PI));
  const blockMs = (block / RATE) * 1000;
  const sorted = [...magnitude].sort((a, b) => a - b);
  const level = sorted[Math.floor(sorted.length * 0.9)] ?? 0;
  const none = { start, onset: null, windows: [], tempo: [] };
  if (!(level > 1e-5)) return none;
  const on = (b) => b >= 0 && b < blocks && magnitude[b] > 0.3 * level;
  const timeOf = (b) => start + (b + 0.5) * blockMs;
  let onsetBlock = -1;
  for (let b = 0; b < blocks; b += 1) {
    if (on(b) && on(b + 1) && on(b + 2)) {
      onsetBlock = b;
      break;
    }
  }
  if (onsetBlock < 0) return none;

  const perWindow = Math.round(WINDOW_MS / blockMs);
  const windows = [];
  for (let w = onsetBlock; w + perWindow <= blocks; w += perWindow) {
    let sum = 0;
    let pairs = 0;
    const voiced = [];
    for (let b = w; b < w + perWindow; b += 1) {
      if (on(b)) voiced.push(b);
      if (b === w || !on(b - 2) || !on(b - 1) || !on(b) || !on(b + 1)) continue;
      const step = wrap(phase[b] - phase[b - 1]);
      const expected = PITCH_HARMONIC * wrap(coarse[b] - coarse[b - 1]);
      sum += step + 2 * Math.PI * Math.round((expected - step) / (2 * Math.PI));
      pairs += 1;
    }
    const offset = pairs >= 3 ? (sum / pairs) * (RATE / block) / (2 * Math.PI) : null;
    const levels = {};
    for (const h of HARMONICS) {
      const m = voiced.length >= 3 ? voiced.reduce((acc, v) => acc + bands[h].magnitude[v], 0) / voiced.length : null;
      levels[h] = m === null ? null : db(m);
    }
    const mean = (list) => (list.some((h) => levels[h] === null) ? null : list.reduce((a, h) => a + levels[h], 0) / list.length);
    const low = mean(LOW);
    const high = mean(HIGH);
    windows.push({
      at: timeOf(w),
      cents: offset === null ? null : cents((PITCH_HARMONIC * f0 + offset) / (PITCH_HARMONIC * f0)),
      level: levels[PITCH_HARMONIC],
      tilt: low === null || high === null ? null : low - high,
    });
  }

  // A marker is a pause of 20 to 100 ms between loud blocks.
  const markers = [];
  const shortest = Math.ceil(20 / blockMs);
  const longest = Math.floor(100 / blockMs);
  let b = onsetBlock;
  while (b < blocks) {
    if (on(b)) {
      b += 1;
      continue;
    }
    let end = b;
    while (end < blocks && !on(end)) end += 1;
    if (end < blocks && end - b >= shortest && end - b <= longest) markers.push(((b + end) / 2) * block);
    b = end;
  }
  const tempo = [];
  for (let i = 1; i < markers.length; i += 1) {
    const spacing = markers[i] - markers[i - 1];
    // A spacing far from one interval means a marker went missing.
    if (Math.abs(spacing - MARKER_SAMPLES) < MARKER_SAMPLES / 4) {
      tempo.push({ at: start + (markers[i] / RATE) * 1000, cents: cents(MARKER_SAMPLES / spacing) });
    }
  }
  return { start, onset: timeOf(onsetBlock), windows, tempo };
}

/** Jitter buffer counters per 100 ms, as changes, for each inbound audio stream. */
export function jitterBuffer(stats, since) {
  const streams = new Map();
  for (const [at, rows] of stats) {
    for (const row of rows) {
      if (row.type !== "inbound-rtp") continue;
      const key = row.ssrc ?? row.mid;
      if (!streams.has(key)) streams.set(key, []);
      streams.get(key).push({ at, ...row });
    }
  }
  const result = [];
  for (const [key, rows] of streams) {
    const steps = [];
    for (let i = 1; i < rows.length; i += 1) {
      const a = rows[i - 1];
      const z = rows[i];
      const emitted = z.jitterBufferEmittedCount - a.jitterBufferEmittedCount;
      steps.push({
        at: z.at - since,
        packets: z.packetsReceived - a.packetsReceived,
        accelerated: z.removedSamplesForAcceleration - a.removedSamplesForAcceleration,
        decelerated: z.insertedSamplesForDeceleration - a.insertedSamplesForDeceleration,
        concealed: z.concealedSamples - a.concealedSamples,
        bufferMs: emitted > 0 ? ((z.jitterBufferDelay - a.jitterBufferDelay) / emitted) * 1000 : null,
        targetMs: emitted > 0 ? ((z.jitterBufferTargetDelay - a.jitterBufferTargetDelay) / emitted) * 1000 : null,
      });
    }
    const last = rows.at(-1);
    const firstPacket = rows.find((row) => row.packetsReceived > 0);
    result.push({
      stream: key,
      firstPacketMs: firstPacket ? firstPacket.at - since : null,
      steps,
      totals: {
        accelerated: last.removedSamplesForAcceleration,
        decelerated: last.insertedSamplesForDeceleration,
        concealed: last.concealedSamples,
        received: last.totalSamplesReceived,
      },
    });
  }
  return result;
}

/** The longest run of consecutive windows off by AUDIBLE_CENTS or more. */
function longestRun(windows) {
  let best = 0;
  let run = 0;
  for (const { cents: c } of windows) {
    run = c !== null && Math.abs(c) >= AUDIBLE_CENTS ? run + 1 : 0;
    best = Math.max(best, run);
  }
  return best;
}

const round = (value, digits = 1) =>
  value === null || value === undefined || !Number.isFinite(value) ? null : Number(value.toFixed(digits));
const maxAbs = (values) => {
  const finite = values.filter((v) => v !== null && Number.isFinite(v)).map(Math.abs);
  return finite.length ? Math.max(...finite) : null;
};

/** The median pitch of each second from the onset on, for a fault that holds for seconds. */
function perSecond(windows, onset) {
  const seconds = [];
  for (const w of windows) {
    const index = Math.floor((w.at - onset) / 1000);
    (seconds[index] ??= []).push(w.cents);
  }
  return Array.from(seconds, (list) => round(median(list ?? [])));
}

/**
 * Everything one scenario measured, relative to the newcomer's click on the
 * channel. On each side the taps of the own microphone carry the own voice;
 * the rest carry the other person's. With `guestVoice` false Greg's
 * microphone was not the measured voice, and only Olga's voice is analysed.
 */
export function summarize(raw, voices, { guestVoice = true } = {}) {
  const joinedAt = raw.guest.events.find(([, type]) => type === "join")?.[0];
  const summary = { sides: {} };
  for (const who of ["owner", "guest"]) {
    const other = who === "owner" ? "guest" : "owner";
    const side = { taps: {}, events: [], jitterBuffer: jitterBuffer(raw[who].stats, joinedAt) };
    for (const [at, type, detail] of raw[who].events) {
      side.events.push([round(at - joinedAt, 0), type, typeof detail === "number" ? round(detail, 0) : detail]);
    }
    for (const [name, tap] of Object.entries(raw[who].taps)) {
      const own = name.startsWith("mic") || name.startsWith("sent");
      const speaker = own ? who : other;
      if (speaker === "guest" && !guestVoice) continue;
      const f0 = voices[speaker];
      const result = analyseTap(tap, f0);
      if (result.onset === null) {
        side.taps[name] = { f0, onsetMs: null };
        continue;
      }
      const first = result.windows.filter((w) => w.at < result.onset + 3000);
      const later = result.windows.filter((w) => w.at > result.onset + 5000);
      const steadyTilt = median(later.map((w) => w.tilt));
      const steadyLevel = median(later.map((w) => w.level));
      const against = (value, steady) => (value === null || steady === null ? null : value - steady);
      const firstTempo = result.tempo.filter((t) => t.at < result.onset + 3000);
      side.taps[name] = {
        f0,
        onsetMs: round(result.onset - joinedAt, 0),
        centsFirst3s: first.map((w) => round(w.cents)),
        maxCentsFirst3s: round(maxAbs(first.map((w) => w.cents))),
        longestRunOver50: longestRun(first),
        steadyCents: round(median(later.map((w) => w.cents)), 2),
        tiltFirst3s: first.map((w) => round(against(w.tilt, steadyTilt))),
        maxTiltDbFirst3s: round(maxAbs(first.map((w) => against(w.tilt, steadyTilt)))),
        levelFirst3s: first.map((w) => round(against(w.level, steadyLevel))),
        tempoFirst3s: firstTempo.map((t) => [round(t.at - result.onset, 0), round(t.cents)]),
        maxTempoCentsFirst3s: round(maxAbs(firstTempo.map((t) => t.cents)) ?? 0),
        centsPerSecond: perSecond(result.windows, result.onset),
      };
    }
    summary.sides[who] = side;
  }
  return summary;
}

const series = (values, length = 40) =>
  values.slice(0, length).map((v) => (v === null || v === undefined ? "." : v.toFixed(0))).join(" ");

/** A plain-text account of one summary. */
export function report(summary) {
  const lines = [];
  for (const [who, side] of Object.entries(summary.sides)) {
    lines.push(`-- ${who === "owner" ? "listener in the call (Olga)" : "newcomer (Greg)"}`);
    for (const [name, tap] of Object.entries(side.taps)) {
      if (tap.onsetMs === null) {
        lines.push(`  ${name.padEnd(7)} f0 ${tap.f0} Hz: no sound`);
        continue;
      }
      lines.push(
        `  ${name.padEnd(7)} f0 ${tap.f0} Hz: onset ${tap.onsetMs} ms after the click; pitch: first 3 s max ${tap.maxCentsFirst3s} c,` +
          ` run >=${AUDIBLE_CENTS} c ${tap.longestRunOver50} windows, steady ${tap.steadyCents} c; tilt max ${tap.maxTiltDbFirst3s} dB;` +
          ` tempo max ${tap.maxTempoCentsFirst3s} c`,
      );
      lines.push(`          cents/50ms: ${series(tap.centsFirst3s)}`);
      lines.push(`          cents/s:    ${series(tap.centsPerSecond, 120)}`);
      lines.push(`          tilt dB/50ms (low minus high, against steady): ${series(tap.tiltFirst3s)}`);
      lines.push(`          level dB/50ms (against steady): ${series(tap.levelFirst3s)}`);
    }
    for (const stream of side.jitterBuffer) {
      if (!stream.totals.received) continue;
      const early = stream.steps.filter((s) => s.at >= stream.firstPacketMs - 100 && s.at < stream.firstPacketMs + 2000);
      lines.push(
        `  jitter buffer ${stream.stream}: first packet ${Math.round(stream.firstPacketMs)} ms; accelerated ${stream.totals.accelerated},` +
          ` decelerated ${stream.totals.decelerated}, concealed ${stream.totals.concealed} samples in all`,
      );
      lines.push(
        `          first 2 s (ms: acc/dec/buffer/target ms): ${early
          .map(
            (s) =>
              `${Math.round(s.at)}:${s.accelerated}/${s.decelerated}/${s.bufferMs === null ? "-" : Math.round(s.bufferMs)}/` +
              `${s.targetMs === null ? "-" : Math.round(s.targetMs)}`,
          )
          .join(" ")}`,
      );
    }
    lines.push(`  events: ${side.events.filter(([, type]) => type !== "tap").map(([at, type]) => `${at}:${type}`).join(" ")}`);
  }
  return lines.join("\n");
}
