// Run with Node 24+ from this checkout. Only synthetic keys from this script
// ever enter the client fixture. The wire values come from the web client.
import { registerHooks } from 'node:module';
import { writeFileSync } from 'node:fs';
import { createInterface } from 'node:readline';
const lib = new URL('../../web/src/stellarr/lib/', import.meta.url);
registerHooks({
  resolve(specifier, context, next) {
    if (specifier.startsWith('@/lib/')) specifier = new URL(specifier.slice(6)+'.ts', lib).href;
    if (specifier.startsWith('./') && !specifier.endsWith('.ts')) specifier += '.ts';
    return next(specifier, context);
  },
});
const load = name => import(new URL('e2ee/'+name+'.ts', lib));
const [keys,epoch,pin,recovery,messages,bytes] = await Promise.all(['keys','epoch','pin','recovery','message','bytes'].map(load));
const b64 = bytes.toBase64;
const code = '12345678-90ABCDEF-12345678-90ABCDEF-12345678-90ABCDEF-12345678-90ABCDEF';
let conversationId = crypto.randomUUID();
// What the test tells the live web client: the conversation, people, keys
// and the devices an epoch must cover.
let ids = {};
const epochId = crypto.randomUUID();
const wire=obj=>Object.fromEntries(Object.entries(obj).map(([k,v])=>[k,v instanceof Uint8Array?b64(v):v]));
const live=process.argv.includes('--interop');
const input=live ? createInterface({input:process.stdin})[Symbol.asyncIterator]() : null;
const receive=async()=>JSON.parse((await input.next()).value);
const respond=obj=>process.stdout.write(JSON.stringify(obj)+'\n');
async function account(){
  const pair=await keys.generateKeyPair(true);
  return {userId:crypto.randomUUID(),publicKey:await keys.exportPublicKey(pair.publicKey),keyId:crypto.randomUUID(), privateKey:pair.privateKey};
}
const [self,peer] = await Promise.all([account(),account()]);
const seed=epoch.newEpochKey();
const backup=await pin.sealBackup(recovery.encodeKeyBackup(await keys.exportPrivateKey(self.privateKey)),recovery.recoveryCredential(code));
if (process.argv.includes('--legacy')) {
  const legacy=await pin.sealBackup(await keys.exportPrivateKey(self.privateKey),'046809');
  respond({setup:{algorithm:'x25519',publicKey:b64(self.publicKey),backup:{version:2,...wire(backup)}},legacy:wire(legacy)});
  process.exitCode = 0;
} else {
if (live) {
  // Pipe protocol for tests/support/social.rs. The server sees only public
  // account keys, protected backups, wrapped epoch material and ciphertext.
  const peerBackup=await pin.sealBackup(recovery.encodeKeyBackup(await keys.exportPrivateKey(peer.privateKey)),recovery.recoveryCredential(recovery.generateRecoveryCode()));
  const setup=(account,box)=>({algorithm:'x25519',publicKey:b64(account.publicKey),backup:{version:2,...wire(box)}});
  respond({guest:setup(self,backup),owner:setup(peer,peerBackup)});
  ids=await receive();
  conversationId=ids.id;
  self.userId=ids.guest;
  peer.userId=ids.owner;
  self.keyId=ids.guestKey;
  peer.keyId=ids.ownerKey;
}
const {authKey}=await pin.derivePinKeys(recovery.recoveryCredential(code),backup.salt,backup.iterations);
const envelope=await epoch.wrapEpochKey(bytes.concatBytes(seed,peer.publicKey),self.publicKey,{conversationId,epochId,recipientKeyId:self.keyId});
const {key}=await epoch.deriveAccountEpoch(seed,peer,self,conversationId,epochId);
const encrypted=await messages.encryptPayload(key,{conversationId,epochId,authorId:peer.userId},{v:1,text:'Zażółć 🌌',attachments:[]});
if (live) {
  const other=await epoch.wrapEpochKey(bytes.concatBytes(seed,self.publicKey),peer.publicKey,{conversationId,epochId,recipientKeyId:peer.keyId});
  respond({epoch:{epochId,version:2,previousEpochId:null,envelopes:[wire(envelope),wire(other)],deviceKeyIds:ids.devices??[]},message:{epochId,...wire(encrypted)}});
  const reply=await receive();
  const plain=await messages.decryptPayload(key,{conversationId,epochId,authorId:self.userId},bytes.fromBase64(reply.iv),bytes.fromBase64(reply.ciphertext));
  if (plain.text!=='Rust → web' || plain.attachments.length!==0) throw new Error('Invalid desktop payload');
  const rotated=await receive();
  const {safetyCode}=await load('safetyCode');
  if ((await safetyCode(self,peer)).join(' ')!==rotated.safety) throw new Error('Safety code differs');
  const envelope2=rotated.epoch.envelopes.find(e=>e.recipientKeyId===peer.keyId);
  const context={conversationId,epochId:rotated.epoch.id};
  const material=await epoch.unwrapEpochMaterial({
    recipientKeyId:peer.keyId, ephemeralPublicKey:bytes.fromBase64(envelope2.ephemeralPublicKey),
    iv:bytes.fromBase64(envelope2.iv), ciphertext:bytes.fromBase64(envelope2.ciphertext)
  },peer.privateKey,context);
  if (b64(material.slice(32))!==b64(self.publicKey)) throw new Error('Invalid peer');
  const opened=await epoch.deriveAccountEpoch(material.slice(0,32),peer,self,conversationId,context.epochId);
  const second=await messages.decryptPayload(opened.key,{...context,authorId:self.userId},bytes.fromBase64(rotated.reply.iv),bytes.fromBase64(rotated.reply.ciphertext));
  if (second.text!=='rotated') throw new Error('Rotated message invalid');
  const {decryptFile}=await load('attachment');
  const [file]=second.attachments;
  const clear=await decryptFile(bytes.fromBase64(rotated.file),file.key,file.iv);
  if (new TextDecoder().decode(clear)!=='opaque transfer') throw new Error('Invalid attachment');
  process.exitCode=0;
} else {
const person=({userId,keyId,publicKey})=>({userId,accountKey:{keyId,algorithm:'x25519',publicKey:b64(publicKey)}});
const recipients=[self,peer].map(({userId,keyId})=>({userId,keyId,kind:'account'}));
const fixture={
  code,params:{salt:b64(backup.salt),iterations:backup.iterations,version:2},proof:b64(authKey),
  answer:{accountKeyId:self.keyId,iv:b64(backup.iv),ciphertext:b64(backup.ciphertext)},
  keys:{conversationId,self:person(self),peer:person(peer),recipients,encryption:{state:'on',currentEpochId:epochId},currentEpoch:{version:2,id:epochId,recipients,envelopes:[wire(envelope)]}},
  message:{epochId,...wire(encrypted)}
};
writeFileSync(new URL('../crates/client/tests/support/web-epoch.json',import.meta.url),JSON.stringify(fixture,null,2)+'\n');
}

}
