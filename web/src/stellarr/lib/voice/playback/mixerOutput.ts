import type { VoiceSettings } from "../settings";
import { audioOutputSelectionSupported } from "./playback";

type RoutableContext = AudioContext & { setSinkId?: (id: string) => Promise<void> };
type OutputSettings = Pick<VoiceSettings, "outputDeviceId" | "outputVolume">;

/**
 * One speaker clock for every strip in a mixer. Playing a new Web Audio
 * stream through an <audio> element starts a second clock for each arrival.
 * Chromium can briefly resample it fast enough to raise the voice's pitch.
 */
export class MixerOutput {
  readonly input: GainNode;
  private level = 0;
  private device: string | null = "";
  private switching: Promise<void> | null = null;

  static create(context: RoutableContext): MixerOutput | null {
    // Keep the element path on browsers where only an element can select
    // speakers, including when a headset is chosen midway through the call.
    if (typeof context.setSinkId !== "function" && audioOutputSelectionSupported()) return null;
    return new MixerOutput(context);
  }

  private constructor(private readonly context: RoutableContext) {
    this.input = context.createGain();
    // No first syllable on the system speaker while a headset is selected.
    this.input.gain.value = 0;
    this.input.connect(context.destination);
  }

  setLevel(outputVolume: number, deafened: boolean): void {
    this.level = deafened ? 0 : Math.min(1, Math.max(0, outputVolume / 100));
    if (!this.switching && this.device !== null) this.input.gain.value = this.level;
  }

  async apply(
    { outputDeviceId, outputVolume }: OutputSettings,
    deafened = false,
    refreshDevice = false,
  ): Promise<void> {
    const id = outputDeviceId ?? "";
    // Hot-plug can change the endpoint behind the same system device id.
    if (this.device === id && (!refreshDevice || !this.context.setSinkId || this.switching)) {
      this.setLevel(outputVolume, deafened);
      return;
    }
    const select = this.context.setSinkId?.bind(this.context);
    if (!select) throw new DOMException("Audio output selection is unsupported", "NotSupportedError");

    // A join or a volume change must not restart a pending device switch.
    // Keep the latest level (including deafen) when the switch completes.
    this.device = id;
    this.input.gain.value = 0;
    const previous = this.switching ?? Promise.resolve();
    const switching = previous.catch(() => undefined).then(() => select(id));
    this.switching = switching;
    this.setLevel(outputVolume, deafened);
    try {
      await switching;
    } catch (error) {
      if (this.switching !== switching) return;
      // Stay silent until the caller chooses a fallback. The same device
      // can be retried if it comes back.
      this.device = null;
      this.switching = null;
      throw error;
    }
    if (this.switching !== switching) return;
    this.switching = null;
    this.input.gain.value = this.level;
  }
}
