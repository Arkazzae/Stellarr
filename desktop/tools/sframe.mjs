// Exercise the actual browser format, using only synthetic test key material.
import { readFileSync } from 'node:fs';
import { strict as assert } from 'node:assert';
import { deriveFrameKey, epochOfKeyId, keyIdOf, parseFrame, openFrame, sealFrame } from '../../web/src/stellarr/lib/voice/e2ee/sframe.ts';
const raw = fill => crypto.subtle.importKey("raw", new Uint8Array(32).fill(fill), "HKDF", false, ["deriveBits"]);
// The call's epochs: the one it starts with and the one a rekey moves to.
const epochs = [{base:await raw(42),epochId:"epoch",sequence:65539},{base:await raw(43),epochId:"later",sequence:65540}];
const identity = (epochId,senderId) => ({epochId,conversationId:"room",senderId});
const outgoing = [];
for (const {packet,plain,clear,counter,track,epoch=0} of JSON.parse(readFileSync(0,"utf8"))) {
  const {base,epochId,sequence} = epochs[epoch];
  const data = Uint8Array.from(packet);
  const parsed = parseFrame(data);
  assert.equal(parsed.clear,clear);
  assert.equal(parsed.counter,counter);
  assert.equal(epochOfKeyId(parsed.kid),sequence & 0xffff);
  const rx = await deriveFrameKey(base,identity(epochId,"native"),parsed.kid,"decrypt");
  assert.deepEqual([...new Uint8Array(await openFrame(rx,parsed,data))],plain);
  const kid = keyIdOf(sequence,new Uint8Array([0,2,3,4,5,track]));
  const tx = await deriveFrameKey(base,identity(epochId,"web"),kid,"encrypt");
  outgoing.push([...await sealFrame(tx,kid,counter,Uint8Array.from(plain),clear)]);
}
process.stdout.write(JSON.stringify(outgoing));
