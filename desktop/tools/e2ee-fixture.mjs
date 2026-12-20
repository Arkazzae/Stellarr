// Run with Node 24+ from this checkout. Only synthetic keys from this script
// ever enter the client fixture. The wire values come from the web client.
import { registerHooks } from 'node:module';
import { writeFileSync } from 'node:fs';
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
const conversationId = crypto.randomUUID(), epochId = crypto.randomUUID();
async function account(){
  const pair=await keys.generateKeyPair(true);
  return {userId:crypto.randomUUID(),publicKey:await keys.exportPublicKey(pair.publicKey),keyId:crypto.randomUUID(), privateKey:pair.privateKey};
}
const [self,peer] = await Promise.all([account(),account()]);
const seed=epoch.newEpochKey();
const backup=await pin.sealBackup(recovery.encodeKeyBackup(await keys.exportPrivateKey(self.privateKey)),recovery.recoveryCredential(code));
const {authKey}=await pin.derivePinKeys(recovery.recoveryCredential(code),backup.salt,backup.iterations);
const envelope=await epoch.wrapEpochKey(bytes.concatBytes(seed,peer.publicKey),self.publicKey,{conversationId,epochId,recipientKeyId:self.keyId});
const {key}=await epoch.deriveAccountEpoch(seed,peer,self,conversationId,epochId);
const encrypted=await messages.encryptPayload(key,{conversationId,epochId,authorId:peer.userId},{v:1,text:'Zażółć 🌌',attachments:[]});
const wire=obj=>Object.fromEntries(Object.entries(obj).map(([k,v])=>[k,v instanceof Uint8Array?b64(v):v]));
const person=({userId,keyId,publicKey})=>({userId,accountKey:{keyId,algorithm:'x25519',publicKey:b64(publicKey)}});
const recipients=[self,peer].map(({userId,keyId})=>({userId,keyId,kind:'account'}));
const fixture={
  code,params:{salt:b64(backup.salt),iterations:backup.iterations,version:2},proof:b64(authKey),
  answer:{accountKeyId:self.keyId,iv:b64(backup.iv),ciphertext:b64(backup.ciphertext)},
  keys:{conversationId,self:person(self),peer:person(peer),recipients,encryption:{state:'on',currentEpochId:epochId},currentEpoch:{version:2,id:epochId,recipients,envelopes:[wire(envelope)]}},
  message:{epochId,...wire(encrypted)}
};
writeFileSync(new URL('../crates/client/tests/support/web-epoch.json',import.meta.url),JSON.stringify(fixture,null,2)+'\n');
