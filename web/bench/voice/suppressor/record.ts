/**
 * The suppressor record: what our noise suppressors' own binaries make of the
 * fixtures, checked against `records/suppressor/`, or written there when
 * STELLARR_VOICE_RECORD=1. The engines are Speex, RNNoise and GTCRN.
 *
 * The binary is the one the browser loads, web/public/audio/<engine>.wasm,
 * which artifacts/assemble.mjs has checked against the manifest, driven in
 * Node through the worklet's own wrapper (`capture/<engine>/`) one render
 * quantum at a time, as the processor drives it. GTCRN's worklet is the
 * published one, web/public/audio/gtcrn-worklet.js, and it is the worklet
 * itself that is driven here: its processor, made with the options
 * noiseSuppression.ts gives it, once its binary has loaded. WebAssembly's
 * arithmetic is the same on every machine, so the output is held exactly, by
 * digest; the gains and the peak say what moved when it does not match.
 *
 * Each run is written as:
 *
 * | Line | What |
 * | --- | --- |
 * | `input` | digest of the int16 samples the binary is given, which is how far the fixture matters to it |
 * | `output` | digest of the int16 samples it gives back |
 * | `gain` | per 10 ms, RMS(out) / RMS(input delayed by the latency) in dB, as in the capture record |
 * | `peak` | the largest output sample in dBFS, and how many went past 0.95 and past 1 |
 *
 * The header holds the frame, the latency and, for Speex, every setting of
 * the preprocessor as a new state reports it through speex_preprocess_ctl,
 * with denoise set on as the wrapper sets it. Speex's latency is measured on
 * the white-noise probe; RNNoise and GTCRN remove that noise, so theirs is
 * measured on a talker, and their output is digested as the float bits it
 * really is, not as int16. GTCRN is given the floats themselves, so its
 * input is digested as float bits too.
 */
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

import {
  FRAME,
  RnnoiseDenoiser,
  instantiateRnnoise,
} from "../../../src/stellarr/lib/voice/capture/rnnoise/denoiser";
import {
  SpeexPreprocessor,
  instantiateSpeex,
  type SpeexExports,
} from "../../../src/stellarr/lib/voice/capture/speex/preprocessor";
import { QUANTUM, SAMPLE_RATE, fixed } from "../dsp";
import { LATENCY_PROBE, TALKERS, buildFixture, fixtureByName } from "../fixtures";
import { LEAD_IN, estimateLatency } from "./quality";
import { blockGains, compareGains, encodeGains, formatPeak, formatRecord, measureLatency, parseRecord } from "../capture/record";

const here = dirname(fileURLToPath(import.meta.url));
export const RECORD_DIR = join(here, "..", "records", "suppressor");
const AUDIO = join(here, "..", "..", "..", "public", "audio");

export const recording = process.env.STELLARR_VOICE_RECORD === "1";

/**
 * Steady noise alone and under speech, the quiet room, silence, impulses, a
 * pitched buzz, and samples past full scale.
 */
export const FIXTURES = [
  "speech",
  "speech-over-fan",
  "fan-speech",
  "fan",
  "keyboard",
  "buzz",
  "silence",
  "clipping",
] as const;

const compiled = new Map<string, WebAssembly.Module>();

function moduleOf(file: string): WebAssembly.Module {
  let module = compiled.get(file);
  if (module === undefined) {
    module = new WebAssembly.Module(readFileSync(join(AUDIO, file)));
    compiled.set(file, module);
  }
  return module;
}

const speexModule = () => moduleOf("speex.wasm");

/** `input` through a fresh denoiser, a render quantum at a time, as the worklet runs it. */
export function runRnnoise(input: Float32Array): Float32Array {
  const denoiser = new RnnoiseDenoiser(instantiateRnnoise(moduleOf("rnnoise.wasm")));
  const output = new Float32Array(input.length);
  for (let at = 0; at + QUANTUM <= input.length; at += QUANTUM) {
    denoiser.run(input.subarray(at, at + QUANTUM), output.subarray(at, at + QUANTUM));
  }
  denoiser.destroy();
  return output;
}

/** FNV-1a over the bit patterns of float32 values: RNNoise's output, exactly as it is. */
function digestFloat32(values: Float32Array): string {
  const bits = new Uint32Array(values.buffer, values.byteOffset, values.length);
  let hash = 0x811c9dc5;
  for (const value of bits) {
    for (let shift = 0; shift < 32; shift += 8) {
      hash ^= (value >>> shift) & 0xff;
      hash = Math.imul(hash, 0x01000193) >>> 0;
    }
  }
  return hash.toString(16).padStart(8, "0");
}

/** The frame the published GTCRN worklet hands the library at 48 kHz: six render quanta. */
const GTCRN_FRAME = 768;

/** What the GTCRN worklet's processor is to this harness: the worklet's own class, one instance per run. */
interface GtcrnNode {
  processor?: unknown;
  port: { onmessage: ((event: { data: unknown }) => void) | null };
  process(inputs: Float32Array[][], outputs: Float32Array[][]): boolean;
}
type GtcrnClass = new (options: { processorOptions: { maxChannels: number; wasmBinary: ArrayBuffer } }) => GtcrnNode;

let gtcrnClass: Promise<GtcrnClass> | undefined;

/**
 * The published worklet, loaded as the render thread loads it: into a scope
 * that has AudioWorkletProcessor, registerProcessor and sampleRate, where it
 * registers its processor class.
 */
function loadGtcrnWorklet(): Promise<GtcrnClass> {
  gtcrnClass ??= (async () => {
    const scope = globalThis as Record<string, unknown>;
    let registered: GtcrnClass | undefined;
    scope.AudioWorkletProcessor = class {
      port: GtcrnNode["port"] = { onmessage: null };
    };
    scope.registerProcessor = (_name: string, processor: GtcrnClass) => {
      registered = processor;
    };
    scope.sampleRate = SAMPLE_RATE;
    await import(/* @vite-ignore */ pathToFileURL(join(AUDIO, "gtcrn-worklet.js")).href);
    if (registered === undefined) throw new Error("gtcrn-worklet.js registered no processor");
    return registered;
  })();
  return gtcrnClass;
}

/**
 * `input` through a fresh GTCRN processor, a render quantum at a time, from
 * the moment its binary has loaded: in the browser the quanta before that
 * pass nothing, which is the load's time, not the engine's sound.
 */
export async function runGtcrn(input: Float32Array): Promise<Float32Array> {
  const Processor = await loadGtcrnWorklet();
  const wasmBinary = readFileSync(join(AUDIO, "gtcrn.wasm"));
  const node = new Processor({
    processorOptions: {
      maxChannels: 1,
      wasmBinary: wasmBinary.buffer.slice(wasmBinary.byteOffset, wasmBinary.byteOffset + wasmBinary.byteLength),
    },
  });
  for (let waited = 0; node.processor === undefined; waited += 1) {
    if (waited > 1000) throw new Error("the GTCRN binary did not load");
    await new Promise((resolve) => setTimeout(resolve, 1));
  }
  const output = new Float32Array(input.length);
  for (let at = 0; at + QUANTUM <= input.length; at += QUANTUM) {
    node.process([[input.subarray(at, at + QUANTUM)]], [[output.subarray(at, at + QUANTUM)]]);
  }
  node.port.onmessage?.({ data: "destroy" });
  return output;
}

/** `input` through a fresh preprocessor, a render quantum at a time, as the worklet runs it. */
export function runSpeex(input: Float32Array): Float32Array {
  const preprocessor = new SpeexPreprocessor(instantiateSpeex(speexModule()), QUANTUM, SAMPLE_RATE);
  const output = new Float32Array(input.length);
  for (let at = 0; at + QUANTUM <= input.length; at += QUANTUM) {
    preprocessor.run(input.subarray(at, at + QUANTUM), output.subarray(at, at + QUANTUM));
  }
  preprocessor.destroy();
  return output;
}

/** FNV-1a over int16 values: the samples' exact identity at the binary's boundary. */
function digestInt16(values: Int16Array): string {
  let hash = 0x811c9dc5;
  for (const value of values) {
    hash ^= value & 0xff;
    hash = Math.imul(hash, 0x01000193) >>> 0;
    hash ^= (value >> 8) & 0xff;
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash.toString(16).padStart(8, "0");
}

/** The samples the wrapper hands the binary: times 32767, clamped, stored as int16. */
function binaryInput(input: Float32Array): Int16Array {
  const values = new Int16Array(input.length);
  for (let i = 0; i < input.length; i += 1) {
    values[i] = Math.max(-32768, Math.min(32767, (input[i] as number) * 32767));
  }
  return values;
}

/** The binary's own int16 output, back from the floats the wrapper made of it. */
function binaryOutput(output: Float32Array): Int16Array {
  const values = new Int16Array(output.length);
  for (let i = 0; i < output.length; i += 1) values[i] = Math.round((output[i] as number) * 32767);
  return values;
}

// From speex/speex_preprocess.h: the GET requests, the type each writes and how to show it.
const SETTINGS: ReadonlyArray<readonly [string, number, "int" | "float", string]> = [
  ["denoise", 1, "int", ""],
  ["noise_suppress", 19, "int", " dB"],
  ["agc", 3, "int", ""],
  ["agc_level", 7, "float", ""],
  ["agc_target", 47, "int", ""],
  ["agc_increment", 27, "int", " dB/s"],
  ["agc_decrement", 29, "int", " dB/s"],
  ["agc_max_gain", 31, "int", " dB"],
  ["vad", 5, "int", ""],
  ["prob_start", 15, "int", "%"],
  ["prob_continue", 17, "int", "%"],
  ["dereverb", 9, "int", ""],
  ["echo_suppress", 21, "int", " dB"],
  ["echo_suppress_active", 23, "int", " dB"],
];

/** Every setting a new state reports, with denoise set on as the wrapper sets it. */
function settings(): string {
  const speex: SpeexExports = instantiateSpeex(speexModule());
  const state = speex.speex_preprocess_state_init(QUANTUM, SAMPLE_RATE);
  const cell = speex.malloc(4);
  const ints = () => new Int32Array(speex.memory.buffer, cell, 1);
  const floats = () => new Float32Array(speex.memory.buffer, cell, 1);
  ints()[0] = 1;
  speex.speex_preprocess_ctl(state, 0, cell);
  const values = SETTINGS.map(([name, request, type, unit]) => {
    speex.speex_preprocess_ctl(state, request, cell);
    const value = type === "int" ? ints()[0] : floats()[0];
    return `${name} ${value}${unit}`;
  });
  speex.free(cell);
  speex.speex_preprocess_state_destroy(state);
  return values.join(", ");
}

export type EngineName = "speex" | "rnnoise" | "gtcrn";

interface Engine {
  file: string;
  /** What the record's first header line says the binary is. */
  binary: string;
  title: string;
  header(latency: number | null): Array<[string, string]>;
  latency(): number | null | Promise<number | null>;
  run(input: Float32Array): Float32Array | Promise<Float32Array>;
  /** The identity of what the binary is given, and of what it gives back. */
  digestInput(input: Float32Array): string;
  digestOutput(output: Float32Array): string;
}

function speexLatency(): number | null {
  const probe = LATENCY_PROBE.build();
  return measureLatency(probe, runSpeex(probe), {
    start: LATENCY_PROBE.windowStart,
    length: LATENCY_PROBE.windowLength,
    maxDelay: LATENCY_PROBE.maxDelay,
  });
}

/** A talker after a silent lead-in, for the engines that take the probe's noise out. */
function talkerProbe(): Float32Array {
  const talker = (TALKERS[1] as (typeof TALKERS)[number]).build();
  const input = new Float32Array(LEAD_IN + talker.length);
  input.set(talker, LEAD_IN);
  return input;
}

/** RNNoise takes the probe's noise out, so its latency is read off a talker after a silent lead-in. */
function rnnoiseLatency(): number {
  const input = talkerProbe();
  return estimateLatency(input, runRnnoise(input));
}

/** GTCRN takes the probe's noise out too. */
async function gtcrnLatency(): Promise<number> {
  const input = talkerProbe();
  return estimateLatency(input, await runGtcrn(input));
}

export const ENGINES: Record<EngineName, Engine> = {
  speex: {
    file: "speex.txt",
    binary: "web/public/audio/speex.wasm, through capture/speex/preprocessor.ts",
    title: "Suppressor record of Speex: what speex.wasm makes of each fixture. See web/bench/voice/README.md.",
    header: (latency) => [
      ["binary", "web/public/audio/speex.wasm, through capture/speex/preprocessor.ts"],
      ["frame", `${QUANTUM} samples at ${SAMPLE_RATE} Hz (${fixed((QUANTUM * 1000) / SAMPLE_RATE, 2)} ms)`],
      ["latency", latency === null ? "none" : `${latency} (${fixed(latency / 48, 2)} ms)`],
      ["settings", settings()],
    ],
    latency: speexLatency,
    run: runSpeex,
    digestInput: (input) => digestInt16(binaryInput(input)),
    digestOutput: (output) => digestInt16(binaryOutput(output)),
  },
  rnnoise: {
    file: "rnnoise.txt",
    binary: "web/public/audio/rnnoise.wasm, through capture/rnnoise/denoiser.ts",
    title: "Suppressor record of RNNoise: what rnnoise.wasm makes of each fixture. See web/bench/voice/README.md.",
    header: (latency) => [
      ["binary", "web/public/audio/rnnoise.wasm, through capture/rnnoise/denoiser.ts"],
      ["frame", `${QUANTUM} samples in a render quantum, ${FRAME} to the library, at ${SAMPLE_RATE} Hz (${fixed((FRAME * 1000) / SAMPLE_RATE, 2)} ms)`],
      ["latency", latency === null ? "none" : `${latency} (${fixed(latency / 48, 2)} ms)`],
    ],
    latency: rnnoiseLatency,
    run: runRnnoise,
    // What the binary is given: the fixture, as the int16-range floats the wrapper scales it to.
    digestInput: (input) => digestInt16(rnnoiseInput(input)),
    digestOutput: digestFloat32,
  },
  gtcrn: {
    file: "gtcrn.txt",
    binary: "web/public/audio/gtcrn.wasm, through the published web/public/audio/gtcrn-worklet.js",
    title: "Suppressor record of GTCRN: what gtcrn.wasm makes of each fixture. See web/bench/voice/README.md.",
    header: (latency) => [
      ["binary", "web/public/audio/gtcrn.wasm, through the published web/public/audio/gtcrn-worklet.js"],
      ["frame", `${QUANTUM} samples in a render quantum, ${GTCRN_FRAME} to the library, at ${SAMPLE_RATE} Hz (${fixed((GTCRN_FRAME * 1000) / SAMPLE_RATE, 2)} ms), run at 16000 Hz`],
      ["latency", latency === null ? "none" : `${latency} (${fixed(latency / 48, 2)} ms)`],
    ],
    latency: gtcrnLatency,
    run: runGtcrn,
    // The worklet copies the floats into the binary's memory as they are.
    digestInput: digestFloat32,
    digestOutput: digestFloat32,
  },
};

/** The fixture as the wrapper hands it over, to the int16 it rounds to: its identity, which is as far as the fixture matters. */
function rnnoiseInput(input: Float32Array): Int16Array {
  const values = new Int16Array(input.length);
  for (let i = 0; i < input.length; i += 1) {
    values[i] = Math.max(-32768, Math.min(32767, Math.round((input[i] as number) * 32768)));
  }
  return values;
}

export interface Outcome {
  name: string;
  problems: string[];
  /** True when this run wrote the record instead of checking it. */
  written: boolean;
}

function readRecord(file: string): string | null {
  try {
    return readFileSync(join(RECORD_DIR, file), "utf8");
  } catch {
    return null;
  }
}

async function engineRun(engine: Engine, name: string, latency: number): Promise<Array<[string, string]>> {
  const input = buildFixture(fixtureByName(name));
  const output = await engine.run(input);
  return [
    ["input", engine.digestInput(input)],
    ["output", engine.digestOutput(output)],
    ["gain", encodeGains(blockGains(input, output, latency))],
    ["peak", formatPeak(output)],
  ];
}

/**
 * The whole record of one engine, checked or written. A run whose input
 * digest moved is reported as a changed fixture, not as changed sound.
 */
export async function checkEngine(name: EngineName): Promise<Outcome> {
  const engine = ENGINES[name];
  const file = engine.file;
  const latency = await engine.latency();
  const runs = [];
  for (const fixture of FIXTURES) runs.push({ label: fixture, lines: await engineRun(engine, fixture, latency ?? 0) });
  const text = formatRecord(engine.header(latency), runs, [
    engine.title,
    "Rewritten only by npm run voice:record, in a commit that names the audible change it intends.",
  ]);
  if (recording) {
    mkdirSync(RECORD_DIR, { recursive: true });
    writeFileSync(join(RECORD_DIR, file), text);
    return { name: file, problems: [], written: true };
  }
  const recordedText = readRecord(file);
  if (recordedText === null) return { name: file, problems: ["no record; run npm run voice:record"], written: false };

  const recorded = parseRecord(recordedText);
  const fresh = parseRecord(text);
  const problems: string[] = [];
  for (const [key, value] of fresh.header) {
    if (recorded.header.get(key) !== value) problems.push(`${key}: "${recorded.header.get(key)}" recorded, "${value}" now`);
  }
  const byLabel = new Map(recorded.runs.map((run) => [run.label, run]));
  for (const run of fresh.runs) {
    const before = byLabel.get(run.label);
    byLabel.delete(run.label);
    if (!before) {
      problems.push(`${run.label}: not recorded`);
      continue;
    }
    if (before.lines.get("input") !== run.lines.get("input")) {
      problems.push(`${run.label}: the fixture is not the audio it was recorded from`);
      continue;
    }
    if (before.lines.get("output") === run.lines.get("output")) continue;
    const gains = compareGains(before.lines.get("gain") ?? "", run.lines.get("gain") ?? "");
    const peak = before.lines.get("peak") === run.lines.get("peak") ? "" : `; peak "${before.lines.get("peak")}" recorded, "${run.lines.get("peak")}" now`;
    problems.push(`${run.label}: the output differs; ${gains ?? "every 10 ms block within 0.1 dB of the record"}${peak}`);
  }
  for (const label of byLabel.keys()) problems.push(`${label}: recorded, no longer run`);
  return { name: file, problems, written: false };
}

/** One line per problem, for an assertion message. */
export function explain(outcome: Outcome): string {
  return `${outcome.name}:\n  ${outcome.problems.join("\n  ")}`;
}
