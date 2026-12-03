// Test helper: a throwaway self-signed certificate for localhost, made in memory with node:crypto and a
// minimal DER writer. Nothing is written to disk and no key is kept in the repository.
import { generateKeyPairSync, sign } from "node:crypto";

const tlv = (tag, ...parts) => {
  const body = Buffer.concat(parts);
  const n = body.length;
  const length = n < 128 ? Buffer.from([n]) : n < 256 ? Buffer.from([0x81, n]) : Buffer.from([0x82, n >> 8, n & 255]);
  return Buffer.concat([Buffer.from([tag]), length, body]);
};
const seq = (...parts) => tlv(0x30, ...parts);
const oid = dotted => {
  const [a, b, ...rest] = dotted.split(".").map(Number);
  const bytes = [40 * a + b];
  for (const value of rest) {
    const chunk = [value & 127];
    for (let v = value >> 7; v > 0; v >>= 7) chunk.unshift((v & 127) | 128);
    bytes.push(...chunk);
  }
  return tlv(0x06, Buffer.from(bytes));
};
const utc = date => tlv(0x17, Buffer.from(date.toISOString().replace(/[-:T]/g, "").slice(2, 14) + "Z"));
const ecdsaSha256 = seq(oid("1.2.840.10045.4.3.2"));
const pem = (label, der) => `-----BEGIN ${label}-----\n${der.toString("base64").match(/.{1,64}/g).join("\n")}\n-----END ${label}-----\n`;

/** Returns { key, cert } as PEM strings: EC P-256, subject and issuer "localhost", SAN localhost and 127.0.0.1, CA true. */
export function selfSigned() {
  const { publicKey, privateKey } = generateKeyPairSync("ec", { namedCurve: "prime256v1" });
  const name = seq(tlv(0x31, seq(oid("2.5.4.3"), tlv(0x0c, Buffer.from("localhost")))));
  const now = Date.now();
  const extensions = seq(
    seq(oid("2.5.29.19"), tlv(0x01, Buffer.from([0xff])), tlv(0x04, seq(tlv(0x01, Buffer.from([0xff]))))),
    seq(oid("2.5.29.17"), tlv(0x04, seq(tlv(0x82, Buffer.from("localhost")), tlv(0x87, Buffer.from([127, 0, 0, 1])))))
  );
  const tbs = seq(
    tlv(0xa0, tlv(0x02, Buffer.from([2]))),
    tlv(0x02, Buffer.from([1, ...crypto.getRandomValues(new Uint8Array(8))].map((byte, at) => (at === 1 ? byte & 0x7f : byte)))),
    ecdsaSha256,
    name,
    seq(utc(new Date(now - 3600e3)), utc(new Date(now + 86400e3))),
    name,
    publicKey.export({ type: "spki", format: "der" }),
    tlv(0xa3, extensions)
  );
  const signature = sign("sha256", tbs, privateKey);
  const cert = seq(tbs, ecdsaSha256, tlv(0x03, Buffer.from([0]), signature));
  return { key: privateKey.export({ type: "pkcs8", format: "pem" }), cert: pem("CERTIFICATE", cert) };
}
