// What a bot plays: Opus packets, and the Ogg files and streams that carry them (RFC 3533, RFC 6716, RFC 7845).
// The reader is strict: bytes that are not what they say are an error, and nothing after them is played.

/** What a packet lasts. The instance takes no other. */
export const packetMs = 20;
export const maxPacketBytes = 1275;

const capture = Buffer.from("OggS");
const headerBytes = 27;

const crcTable = Uint32Array.from({ length: 256 }, (_, byte) => {
  let crc = byte << 24;
  for (let bit = 0; bit < 8; bit++) crc = crc & 0x80000000 ? (crc << 1) ^ 0x04c11db7 : crc << 1;
  return crc >>> 0;
});

/** The checksum of a page, whose own four bytes count as zero. */
function checksum(page) {
  let crc = 0;
  for (let at = 0; at < page.length; at++) crc = (crc << 8) ^ crcTable[(crc >>> 24) ^ (at >= 22 && at < 26 ? 0 : page[at])];
  return crc >>> 0;
}

/** Why the packet cannot be played, or undefined for one that can: one Opus frame of 20 ms. */
export function packetFault(packet) {
  if (!(packet instanceof Uint8Array)) return "a packet must be a Uint8Array";
  if (packet.length < 1 || packet.length > maxPacketBytes) return `a packet has 1 to ${maxPacketBytes} bytes, found ${packet.length}`;
  const config = packet[0] >> 3;
  const lasts = config < 12 ? [10, 20, 40, 60][config % 4] : config < 16 ? [10, 20][config % 2] : [2.5, 5, 10, 20][config % 4];
  const frames = packet[0] & 3;
  if (lasts === packetMs && frames === 0) return undefined;
  return `every packet must hold one frame of 20 ms, found ${frames === 0 ? "one" : frames === 3 ? "several" : "two"} of ${lasts} ms (with FFmpeg: -c:a libopus -frame_duration 20)`;
}

/** Whether the first bytes of a source are those of an Ogg file. No packet that can be played begins with an "O". */
export const isOgg = bytes => bytes[0] === capture[0];

/** Takes the bytes of an Ogg Opus stream in pieces of any size and gives the packets of its sound. */
export class OggReader {
  #rest = Buffer.alloc(0);
  #serial = null; // of the Opus stream that is being read
  #headers = 0; // how many of its packets to come are no sound
  #parts = []; // of a packet that goes on on the next page
  #skipping = false; // the rest of a packet whose beginning is not here

  /** The packets that end in `bytes`. */
  push(bytes) {
    this.#rest = Buffer.concat([this.#rest, bytes]); // a copy: the source may use its own bytes again
    const packets = [];
    for (let page; (page = this.#page()); ) this.#read(page, packets);
    return packets;
  }

  /** The source has ended: an error when it did so in the middle of something. */
  end() {
    if (this.#rest.length) throw new Error("the Ogg stream ends in the middle of a page");
    if (this.#serial === null) throw new Error("the Ogg stream has no Opus sound in it");
  }

  /** Cuts the next whole page off the bytes that wait. */
  #page() {
    const rest = this.#rest;
    const seen = Math.min(rest.length, capture.length);
    if (!rest.subarray(0, seen).equals(capture.subarray(0, seen))) throw new Error("the Ogg stream is broken: a page does not begin where it should");
    if (rest.length < headerBytes) return null;
    if (rest[4] !== 0) throw new Error(`the Ogg stream has version ${rest[4]}, which this reader does not know`);
    const table = headerBytes + rest[26];
    if (rest.length < table) return null;
    let size = table;
    for (let at = headerBytes; at < table; at++) size += rest[at];
    if (rest.length < size) return null;
    const page = rest.subarray(0, size);
    if (checksum(page) !== page.readUInt32LE(22)) throw new Error("the Ogg stream is broken: the checksum of a page is wrong");
    this.#rest = rest.subarray(size);
    return { continued: (page[5] & 1) !== 0, first: (page[5] & 2) !== 0, serial: page.readUInt32LE(14), lengths: page.subarray(headerBytes, table), body: page.subarray(table) };
  }

  #read({ continued, first, serial, lengths, body }, packets) {
    if (first) {
      // Another stream beside the sound, such as a cover, is left out. Another Opus stream after this one is the next
      // track of a radio, which begins with headers of its own.
      if (body.subarray(0, 8).toString("latin1") !== "OpusHead") return;
      this.#begin(serial, body);
      return;
    }
    if (this.#serial === null) throw new Error("the Ogg stream has no Opus sound in it");
    if (serial !== this.#serial) return;
    if (!continued) this.#parts = [];
    else if (this.#parts.length === 0) this.#skipping = true;
    let from = 0;
    let to = 0;
    lengths.forEach((length, at) => {
      to += length;
      if (length === 255 && at < lengths.length - 1) return;
      this.#parts.push(body.subarray(from, to));
      from = to;
      if (length === 255) return; // it goes on on the next page
      const packet = this.#parts.length > 1 ? Buffer.concat(this.#parts) : this.#parts[0];
      this.#parts = [];
      if (this.#skipping) this.#skipping = false;
      else if (this.#headers > 0) this.#headers--;
      else packets.push(packet);
    });
    // The comments may hold a picture of megabytes, which nobody looks at.
    if (this.#headers > 0 && this.#parts.length) this.#parts = [Buffer.alloc(0)];
    if (this.#parts.reduce((sum, part) => sum + part.length, 0) > maxPacketBytes) throw new Error("the Ogg stream is broken: a packet does not end");
  }

  #begin(serial, head) {
    if (head.length < 19 || head[8] >> 4 !== 0) throw new Error("the Ogg stream has an Opus header this reader does not know");
    if (head[9] < 1 || head[9] > 2 || head[18] !== 0) throw new Error(`the sound must be mono or stereo, found ${head[9]} channels`);
    this.#serial = serial;
    this.#headers = 1;
    this.#parts = [];
    this.#skipping = false;
  }
}
