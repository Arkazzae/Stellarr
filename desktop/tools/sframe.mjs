// Exercise the actual browser format, using only synthetic test key material.
import { readFileSync } from 'node:fs';
import { strict as assert } from 'node:assert';
import { deriveFrameKey, keyIdOf, parseFrame, openFrame, sealFrame } from '../../web/src/stellarr/lib/voice/e2ee/sframe.ts';
const base = await crypto.subtle.importKey("raw", new Uint8Array(32).fill(42), "HKDF", false, ["deriveBits"]);
const identity = senderId => ({epochId:"epoch",conversationId:"room",senderId});
const outgoing = [];
for (const {packet,plain,clear,counter,track} of JSON.parse(readFileSync(0,"utf8"))) {
  const data = Uint8Array.from(packet);
  const parsed = parseFrame(data);
  assert.equal(parsed.clear,clear);
  assert.equal(parsed.counter,counter);
  const rx = await deriveFrameKey(base,identity("native"),parsed.kid,"decrypt");
  assert.deepEqual([...new Uint8Array(await openFrame(rx,parsed,data))],plain);
  const kid = keyIdOf(65539,new Uint8Array([0,2,3,4,5,track]));
  const tx = await deriveFrameKey(base,identity("web"),kid,"encrypt");
  outgoing.push([...await sealFrame(tx,kid,counter,Uint8Array.from(plain),clear)]);
}
process.stdout.write(JSON.stringify(outgoing));
