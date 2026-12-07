const randomUUID = () => globalThis.crypto.randomUUID();

/** A refusal with an HTTP status and, for `session.storage`, the `error.code` the frame reads. */
export function fail(status, message, code) {
  throw Object.assign(new Error(message), code === undefined ? { status } : { status, code });
}

export function record(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

const defaults = {
  stateBytes: 256 * 1024, messageBytes: 64 * 1024, writesPerSecond: 32,
  messagesPerSecond: 96, graceSeconds: 10, emptySeconds: 120, maxParticipants: 128,
};
const heartbeatMs = 5000;
const ledgerEntries = 4096;
const ledgerByteLimit = 4 * 1024 * 1024;
const byteSize = value => {
  const text = JSON.stringify(value);
  return typeof Buffer === "undefined" ? globalThis.utf8ByteLength(text) : Buffer.byteLength(text);
};
const validLabel = value => typeof value === "string" && value.length > 0 && value.length <= 128;
const utf8Length = text => typeof Buffer === "undefined" ? globalThis.utf8ByteLength(text) : Buffer.byteLength(text);

/**
 * Shared storage (`session.storage`) as the server and `stellarr dev` keep it.
 * sdk/test/fixtures/storage-limits.json holds both to these numbers. Totals per
 * activity count the instance scope, every channel and every account's own
 * scope together.
 */
export const storageLimits = Object.freeze({
  keyBytes: 256, valueBytes: 64 * 1024, records: 10000, recordBytes: 32 * 1024 * 1024, channelRecords: 2000,
  accountRecords: 2000, notices: 64,
  listLimit: 100, listDefault: 50, pageBytes: 1024 * 1024,
  boardName: 64, boards: 64, channelBoards: 16, entryDataBytes: 4 * 1024, boardEntries: 100000,
  topLimit: 100, topDefault: 10,
  fileBytes: 16 * 1024 * 1024, files: 10000, activityFileBytes: 512 * 1024 * 1024,
  accountFileBytes: 64 * 1024 * 1024, channelFileBytes: 128 * 1024 * 1024,
  transfers: 4, transfersWaiting: 32, callsPerSecond: 16,
});
// Whether each call needs a seat, or under host authority the host. Reads
// need a live lease only, and so does a file's delete: its author deletes it
// whatever their seat, and under host authority the host deletes any file,
// which the transport decides from `actor` and `host`.
const storageCalls = {
  recordGet: false, recordList: false, recordSet: true, recordDelete: true,
  boardTop: false, boardGet: false, boardSave: true, boardRemove: true,
  fileInfo: false, fileGet: false, fileList: false, filePut: true, fileDelete: false,
};
// The server names each file; a media type is metadata, never what serves it.
const fileId = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const mediaType = /^[a-z0-9][a-z0-9!#$&^_.+-]{0,63}\/[a-z0-9][a-z0-9!#$&^_.+-]{0,63}$/;
// Control characters (C0, DEL, C1) and unpaired surrogates never name a record.
const unsafeKey = /[\u0000-\u001f\u007f-\u009f]|[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/;
const boardName = /^[a-z0-9._-]{1,64}$/;
// Where a call reaches: the instance, the room's channel, or the caller's own
// account (`mine`), which only that account reads or writes.
const storageScopes = ["instance", "channel", "mine"];

function storageKey(value, field = "key") {
  if (typeof value !== "string" || !value || unsafeKey.test(value)) fail(400, "Invalid record " + field + ".");
  if (utf8Length(value) > storageLimits.keyBytes) fail(413, "The record " + field + " is longer than 256 bytes.", "tooLarge");
  return value;
}
function storageJson(value, limit, what) {
  if (value === undefined) fail(400, "Expected JSON " + what + ".");
  const text = JSON.stringify(value);
  if (text === undefined) fail(400, "Expected JSON " + what + ".");
  const bytes = utf8Length(text);
  if (bytes > limit) fail(413, "The " + what + " is larger than " + limit / 1024 + " KiB.", "tooLarge");
  return { text, bytes };
}
function storageCount(value, low, high, fallback, what) {
  if (value === undefined) return fallback;
  if (!Number.isSafeInteger(value) || value < low || value > high) fail(400, "Invalid " + what + ".");
  return value;
}
function storageFile(value) {
  if (typeof value !== "string" || !fileId.test(value)) fail(404, "No such file.", "notFound");
  return value;
}
function storageRevision(value) {
  if (value === undefined) return undefined;
  if (!Number.isSafeInteger(value) || value < 0) fail(400, "Invalid expected revision.");
  return value;
}

function checkObject(value, limit) {
  if (!record(value)) fail(400, "Expected a JSON object.");
  if (byteSize(value) > limit) fail(413, "State is too large.");
}

function acceptRate(timestamps, count, time) {
  while (timestamps.length && timestamps[0] <= time - 1000) timestamps.shift();
  if (timestamps.length >= count) fail(429, "Participant rate limit reached.");
  timestamps.push(time);
}

// The authority receives an authenticated person from its transport. It derives every
// sender, seat and host check from that identity; none is accepted from activity data.
export function createRoom({ authority = "shared", seats, permissions = [], limits: overrides, clock = Date.now } = {}) {
  const limits = { ...defaults, ...overrides };
  const hosted = authority === "host";
  const members = new Map();
  const retired = new Set();
  const assignments = new Map();
  const commands = new Map();
  const pending = new Map();
  let sessionId = randomUUID();
  let host = null;
  let epoch = 0;
  let version = 0;
  let revision = 0;
  let state;
  let history = [];
  let historyBytes = 0;
  let ledgerBytes = 0;
  let emptyAt = null;
  let ended = false;

  function setHost(id) {
    if (host !== id) { host = id; epoch++; version++; }
  }

  function elect() {
    if (hosted && !members.get(host)?.seated)
      setHost([...members.values()].find(member => member.seated && member.connected)?.id ?? null);
  }

  function refusePending(id) {
    for (const [key, command] of pending) {
      if (command.from !== id) continue;
      command.outcome = { error: "This player left their seat." };
      pending.delete(key);
    }
  }

  /** Notices a frame will not hear: it reads again what it shows once it is back. */
  function lose(member) {
    if (!member.watching?.size) return;
    member.notices = [];
    member.missed = true;
  }

  function remove(member, time) {
    retired.add(member.frame);
    members.delete(member.id);
    assignments.delete(member.id);
    refusePending(member.id);
    version++;
    if (!members.size) emptyAt = time;
  }

  function expire(time) {
    for (const member of members.values()) {
      const offlineAt = member.lastSeen + heartbeatMs;
      if (member.connected && time >= offlineAt) {
        member.connected = false;
        member.offlineAt = offlineAt;
        member.messages = [];
        lose(member);
        version++;
      }
      const until = member.offlineAt + limits.graceSeconds * 1000;
      if (!member.connected && time >= until) remove(member, until);
    }
    elect();
    if (emptyAt !== null && time >= emptyAt + limits.emptySeconds * 1000) {
      sessionId = randomUUID();
      state = undefined;
      revision = 0;
      history = [];
      historyBytes = 0;
      commands.clear();
      pending.clear();
      ledgerBytes = 0;
      retired.clear();
      emptyAt = null;
      version++;
    }
  }

  function publicPerson({ id, name, username, avatar, connected }) { return { id, name, username, avatar, connected }; }
  function view(member, time) {
    return {
      version, now: time, host, epoch,
      participants: [...members.values()].map(publicPerson),
      seats: [...members.values()].filter(item => item.seated).map(item => item.id),
      assignment: member.seated ? assignments.get(member.id) ?? null : null,
    };
  }

  function changes(after) {
    if (after === revision) return [];
    if (Number.isInteger(after) && history.length && after >= history[0].revision - 1 && after < revision)
      return history.filter(item => item.revision > after).map(({ state, revision }) => ({ state, revision }));
    return [{ state, revision }];
  }
  function commit(next) {
    state = next;
    revision++;
    const bytes = byteSize(next);
    history.push({ revision, state, bytes });
    historyBytes += bytes;
    while (history.length > 64 || historyBytes > 1048576) historyBytes -= history.shift().bytes;
  }
  function patched(patch) {
    checkObject(patch, limits.stateBytes);
    const next = { ...state, ...patch };
    checkObject(next, limits.stateBytes);
    return next;
  }
  function requireSeat(member) {
    if (!member.seated) fail(403, "A playing seat is required.");
  }
  function requireHost(member, input) {
    if (!hosted || host !== member.id || epoch !== input.epoch) fail(409, "The host changed.");
  }

  function open(person, input, time) {
    checkObject(input.initialState, limits.stateBytes);
    if (retired.has(input.frame)) fail(403, "This frame is no longer active.");
    if (retired.size >= 16384) fail(429, "Session frame limit reached.");
    let member = members.get(person.id);
    if (!member) {
      if (members.size >= limits.maxParticipants) fail(429, "The session is full.");
      const occupied = [...members.values()].filter(item => item.seated).length;
      member = { id: person.id, seated: seats == null || occupied < seats, writes: [], sends: [], stores: [] };
      members.set(person.id, member);
    }
    if (member.frame !== input.frame) {
      if (member.frame) retired.add(member.frame);
      // A new frame starts with no messages and watches nothing yet.
      Object.assign(member, { frame: input.frame, sequence: 0, committedRevision: 0, messages: [],
        watching: new Set(), notices: [], missed: false });
    }
    Object.assign(member, { name: person.name, username: person.username, avatar: person.avatar ?? null, connected: true, suspended: false, lastSeen: time });
    emptyAt = null;
    state ??= input.initialState;
    version++;
    elect();
    return { sessionId, me: publicPerson(member), authority, permissions, limits,
      changes: [{ revision, state }], ...view(member, time) };
  }

  function message(member, input, time, delivery) {
    if (!validLabel(input.kind) || input.data === undefined ||
        (input.to !== undefined && !validLabel(input.to))) fail(400, "Invalid message.");
    if (input.binary) {
      if (typeof input.data !== "string" || !/^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?$/.test(input.data))
        fail(400, "Invalid binary message.");
    }
    const size = input.binary ? input.data.length / 4 * 3 - (input.data.endsWith("==") ? 2 : Number(input.data.endsWith("="))) : byteSize(input.data);
    if (size > limits.messageBytes) fail(413, "Message is too large.");
    if (input.epoch !== undefined) requireHost(member, input);
    acceptRate(member.sends, limits.messagesPerSecond, time);
    const event = { from: member.id, kind: input.kind, data: input.data, binary: !!input.binary, latest: !!input.latest };
    for (const recipient of members.values()) {
      if (!recipient.connected || (input.to === undefined ? recipient === member : recipient.id !== input.to)) continue;
      if (delivery?.message(recipient.id, event)) continue;
      if (input.latest) recipient.messages = recipient.messages.filter(old =>
        !(old.latest && old.from === event.from && old.kind === event.kind));
      if (recipient.messages.length >= 32) recipient.messages.shift();
      recipient.messages.push(event);
    }
    return { accepted: true };
  }

  /**
   * Checks a call on shared storage and says what the transport may do: the
   * call with its arguments in normal form, who makes it (`actor`), whose
   * board entry it concerns (`person`) and whether the caller is the elected
   * host. The transport owns the data, keyed by the release's source and
   * activity, and by the room's channel for `scope: "channel"`; a personal
   * room has no channel and the transport refuses that scope there.
   */
  function storage(member, input, time) {
    if (!permissions.includes("storage.shared"))
      fail(403, "This activity did not ask for shared storage.", "permission");
    const seated = Object.prototype.hasOwnProperty.call(storageCalls, input.call) ? storageCalls[input.call] : undefined;
    // An account's own scope keeps records and files, and no boards.
    if (seated === undefined || !storageScopes.includes(input.scope) || (input.scope === "mine" && input.call.startsWith("board")))
      fail(400, "Unknown storage call.");
    try { acceptRate(member.stores, storageLimits.callsPerSecond, time); }
    catch (error) { fail(429, error.message, "rateLimited"); }
    // The account's own data is its own to write, whatever its seat and whoever hosts.
    const own = input.scope === "mine";
    const leading = !own && hosted && host === member.id;
    if (seated && !own && !(hosted ? leading : member.seated))
      fail(403, hosted ? "Only the host writes shared data." : "Spectators read shared data only.", "readOnly");
    const call = { scope: input.scope, call: input.call, actor: member.id, host: leading };
    switch (input.call) {
      case "recordGet": return { ...call, key: storageKey(input.key) };
      case "recordDelete": return { ...call, key: storageKey(input.key), expected: storageRevision(input.expected) };
      case "recordSet": {
        const { text, bytes } = storageJson(input.value, storageLimits.valueBytes, "record value");
        return { ...call, key: storageKey(input.key), value: text, bytes, expected: storageRevision(input.expected) };
      }
      case "recordList": {
        const prefix = input.prefix === undefined || input.prefix === "" ? "" : storageKey(input.prefix, "prefix");
        const after = input.after === undefined || input.after === null ? undefined : storageKey(input.after, "cursor");
        return { ...call, prefix, after,
          limit: storageCount(input.limit, 1, storageLimits.listLimit, storageLimits.listDefault, "page size") };
      }
      case "fileInfo":
      case "fileGet":
      case "fileDelete": return { ...call, file: storageFile(input.file) };
      case "fileList": return { ...call,
        after: input.after === undefined || input.after === null ? undefined : storageFile(input.after),
        limit: storageCount(input.limit, 1, storageLimits.listLimit, storageLimits.listDefault, "page size") };
      case "filePut": {
        const name = input.name;
        if (typeof name !== "string" || !name || unsafeKey.test(name)) fail(400, "Invalid file name.");
        if (utf8Length(name) > storageLimits.keyBytes) fail(413, "The file name is longer than 256 bytes.", "tooLarge");
        if (typeof input.type !== "string" || !mediaType.test(input.type)) fail(400, "Invalid media type.");
        if (!Number.isSafeInteger(input.bytes) || input.bytes < 0) fail(400, "Invalid file size.");
        if (input.bytes > storageLimits.fileBytes) fail(413, "The file is larger than 16 MiB.", "tooLarge");
        return { ...call, name, type: input.type, bytes: input.bytes };
      }
    }
    if (typeof input.board !== "string" || !boardName.test(input.board)) fail(400, "Invalid board name.");
    const order = input.order === undefined ? "desc" : input.order;
    if (order !== "desc" && order !== "asc") fail(400, 'Expected the order "desc" or "asc".');
    // Each account writes its own entry; the host may write anybody's in the session.
    let person = member.id;
    if (input.call === "boardSave" || input.call === "boardRemove") {
      if (input.for !== undefined && input.for !== member.id) {
        if (!leading) fail(403, "Only the host writes another person's entry.", "readOnly");
        if (typeof input.for !== "string" || !members.has(input.for)) fail(404, "That person is not in this session.", "notFound");
        person = input.for;
      }
    } else if (input.person !== undefined && input.person !== null) {
      if (!validLabel(input.person)) fail(400, "Invalid person.");
      person = input.person;
    }
    const board = { ...call, board: input.board, person };
    switch (input.call) {
      case "boardSave": {
        if (typeof input.score !== "number" || !Number.isFinite(input.score)) fail(400, "Expected a finite score.");
        if (input.keep !== undefined && input.keep !== "higher" && input.keep !== "lower")
          fail(400, 'Expected keep "higher" or "lower".');
        const data = input.data === undefined || input.data === null ? null
          : storageJson(input.data, storageLimits.entryDataBytes, "entry data").text;
        return { ...board, score: input.score, data, keep: input.keep ?? null };
      }
      case "boardRemove": return board;
      case "boardGet": return { ...board, order };
      default: return { ...board, order,
        limit: storageCount(input.limit, 1, storageLimits.topLimit, storageLimits.topDefault, "page size"),
        offset: storageCount(input.offset, 0, storageLimits.boardEntries - 1, 0, "offset") };
    }
  }

  /**
   * Which scopes of shared storage this frame hears about. Each call names
   * all of them; an empty list stops it. The transport tells the room of each
   * record that changes (`stored` below), and the frame reads the notices.
   */
  function watch(member, input, time) {
    if (!permissions.includes("storage.shared"))
      fail(403, "This activity did not ask for shared storage.", "permission");
    if (!Array.isArray(input.scopes) || input.scopes.length > storageScopes.length ||
        input.scopes.some(scope => !storageScopes.includes(scope)) || new Set(input.scopes).size !== input.scopes.length)
      fail(400, "Invalid watch.");
    try { acceptRate(member.stores, storageLimits.callsPerSecond, time); }
    catch (error) { fail(429, error.message, "rateLimited"); }
    member.watching = new Set(input.scopes);
    member.notices = member.notices.filter(notice => member.watching.has(notice.scope));
    if (!member.watching.size) member.missed = false;
    return { watching: [...member.watching] };
  }

  function commandKey(person, id) { return JSON.stringify([person, id]); }
  function submit(member, input, time, delivery) {
    if (!hosted) fail(400, "Commands require host authority.");
    if (!validLabel(input.id) || !validLabel(input.kind) || input.data === undefined) fail(400, "Invalid command.");
    const dataBytes = byteSize(input.data);
    if (dataBytes > limits.messageBytes) fail(413, "Command is too large.");
    const key = commandKey(member.id, input.id);
    const known = commands.get(key);
    if (known) {
      if (known.kind !== input.kind || JSON.stringify(known.data) !== JSON.stringify(input.data))
        fail(409, "This command ID belongs to a different request.");
      return known.outcome ?? { pending: true };
    }
    requireSeat(member);
    if (commands.size >= ledgerEntries || pending.size >= 128 || ledgerBytes + dataBytes > ledgerByteLimit)
      fail(429, "Command capacity reached.");
    acceptRate(member.sends, limits.messagesPerSecond, time);
    const command = { from: member.id, id: input.id, kind: input.kind, data: input.data };
    ledgerBytes += dataBytes;
    commands.set(key, command);
    pending.set(key, command);
    delivery?.command(host);
    return { pending: true };
  }

  function decide(member, input, time) {
    requireHost(member, input);
    const key = commandKey(input.from, input.id);
    const command = commands.get(key);
    if (!command) fail(404, "Unknown command.");
    if (command.outcome) return { revision, changes: changes(input.expected) };
    if (input.expected !== revision || (input.version !== undefined && input.version !== version))
      return { conflict: true, changes: changes(input.expected) };
    if (input.error !== undefined) {
      if (typeof input.error !== "string" || input.error.length > 512)
        fail(400, "Invalid command refusal.");
      command.outcome = { error: input.error || "Command refused." };
    } else {
      const resultBytes = input.result === undefined ? 0 : byteSize(input.result);
      if (resultBytes > limits.messageBytes || ledgerBytes + resultBytes > ledgerByteLimit) fail(413, "Result is too large.");
      const next = input.patch === undefined ? state : patched(input.patch);
      if (input.assignments !== undefined) {
        checkObject(input.assignments, limits.stateBytes);
        const checkpoint = new Map(assignments);
        for (const [id, value] of Object.entries(input.assignments)) {
          if (!members.get(id)?.seated) fail(400, "Assignment recipient has no seat.");
          if (value === null) checkpoint.delete(id);
          else checkpoint.set(id, value);
        }
        checkObject(Object.fromEntries(checkpoint), limits.stateBytes);
        acceptRate(member.writes, limits.writesPerSecond, time);
        assignments.clear();
        for (const [id, value] of checkpoint) assignments.set(id, value);
        version++;
      } else {
        acceptRate(member.writes, limits.writesPerSecond, time);
      }
      commit(next);
      ledgerBytes += resultBytes;
      command.outcome = { result: input.result, revision };
    }
    pending.delete(key);
    return { revision, changes: changes(input.expected) };
  }

  function room(person, input, delivery) {
    if (ended) fail(410, "The session ended.");
    if (!record(input) || typeof input.frame !== "string" || input.frame.length !== 36) fail(400, "Invalid session request.");
    const time = clock();
    expire(time);
    if (input.op === "open") return open(person, input, time);
    const member = members.get(person.id);
    if (member?.frame !== input.frame) fail(403, "This frame is no longer active.");
    if (!member.connected && input.op !== "disconnect" && input.op !== "close") {
      if (member.suspended || input.op !== "read") fail(409, "The frame is disconnected.");
      member.connected = true;
      version++;
      elect();
    }
    if (typeof person.name === "string") updateProfile(person);
    member.lastSeen = time;
    switch (input.op) {
      case "read": {
        const metadata = input.roomEvents === true && input.version === version
          ? { version, epoch, now: time } : view(member, time);
        const response = { ...metadata, changes: changes(input.after), messages: member.messages.splice(0) };
        if (member.notices.length) response.stored = member.notices.splice(0);
        if (member.missed) { response.storedMissed = true; member.missed = false; }
        if (host === person.id && pending.size) {
          response.command = pending.values().next().value;
          response.commandRevision = revision;
          response.checkpoint = Object.fromEntries(assignments);
        }
        return response;
      }
      // The transport owns private storage. Validate the frame and payload here first.
      case "loadProgress": return {};
      case "saveProgress":
        checkObject(input.data, 64 * 1024);
        if (!Number.isSafeInteger(input.expected) || input.expected < 0 || input.expected >= Number.MAX_SAFE_INTEGER)
          fail(400, "Expected a progress revision.");
        acceptRate(member.writes, limits.writesPerSecond, time);
        return {};
      // As with progress, the transport owns the data and acts on this verdict.
      case "storage": return storage(member, input, time);
      case "watch": return watch(member, input, time);
      case "sync": return { ...view(member, time), changes: changes(input.after) };
      case "write": {
        requireSeat(member);
        if (hosted) requireHost(member, input);
        if (!Number.isSafeInteger(input.sequence) || input.sequence < 1 || input.sequence < member.sequence)
          fail(400, "Invalid write sequence.");
        if (input.sequence === member.sequence) return { revision: member.committedRevision, changes: changes(input.after) };
        if (input.expected !== undefined && input.expected !== revision) return { conflict: true, changes: changes(input.after) };
        const next = patched(input.patch);
        acceptRate(member.writes, limits.writesPerSecond, time);
        commit(next);
        member.sequence = input.sequence;
        member.committedRevision = revision;
        return { revision, changes: changes(input.after) };
      }
      case "send": return message(member, input, time, delivery);
      case "submit": return submit(member, input, time, delivery);
      case "decide": return decide(member, input, time);
      case "transfer":
        requireHost(member, input);
        if (!members.get(input.to)?.connected || !members.get(input.to).seated) fail(409, "Choose a connected player.");
        setHost(input.to);
        return view(member, time);
      case "checkpoint":
        requireHost(member, input);
        return { state, revision, assignments: Object.fromEntries(assignments) };
      case "seat": {
        if (typeof input.claim !== "boolean") fail(400, "Invalid seat request.");
        if (input.claim && !member.seated && seats != null && [...members.values()].filter(item => item.seated).length >= seats)
          fail(409, "All playing seats are taken.");
        if (member.seated !== input.claim) {
          member.seated = input.claim;
          if (!member.seated) { assignments.delete(member.id); refusePending(member.id); }
          version++;
          elect();
        }
        return view(member, time);
      }
      case "disconnect":
        member.suspended = true;
        if (member.connected) {
          member.connected = false;
          member.offlineAt = time;
          member.messages = [];
          lose(member);
          version++;
        }
        return { disconnected: true };
      case "close":
        remove(member, time);
        elect();
        return { closed: true };
      default: fail(400, "Unknown session operation.");
    }
  }
  function updateProfile({ id, name, username, avatar = null }) {
    const member = members.get(id);
    if (member && (member.name !== name || member.username !== username || member.avatar !== avatar)) {
      Object.assign(member, { name, username, avatar });
      version++;
    }
  }
  room.updateProfile = updateProfile;
  /**
   * A record of shared storage changed: `notice` is `{ scope, key, revision,
   * deleted, author, updatedAt }` as this room's frames see it. The transport
   * calls this after the change is kept, on every room of the activity the
   * scope reaches. `owner` names the account whose own scope it is (`mine`),
   * and `skip` the person whose frame in this room made the change, who knows
   * of it already. Notices of one key replace each other; a frame that has
   * more waiting than it can hold, or that is away, hears that it missed
   * some. Answers who has notices to read.
   */
  room.stored = (notice, { owner, skip } = {}) => {
    const woken = [];
    if (ended || !storageScopes.includes(notice?.scope) || typeof notice.key !== "string") return woken;
    for (const member of members.values()) {
      if (!member.watching?.has(notice.scope) || member.id === skip) continue;
      if (notice.scope === "mine" && member.id !== owner) continue;
      if (!member.connected) { lose(member); continue; }
      member.notices = member.notices.filter(old => old.scope !== notice.scope || old.key !== notice.key);
      if (member.notices.length >= storageLimits.notices) lose(member);
      else member.notices.push({ scope: notice.scope, key: notice.key, revision: notice.revision, deleted: notice.deleted === true,
        author: notice.author ?? null, updatedAt: notice.updatedAt });
      woken.push(member.id);
    }
    return woken;
  };
  const originalSessionId = sessionId;
  room.expired = () => {
    expire(clock());
    return sessionId !== originalSessionId;
  };
  room.revoke = id => {
    const member = members.get(id);
    if (member) { remove(member, clock()); elect(); }
  };
  room.end = () => { ended = true; members.clear(); commands.clear(); pending.clear(); assignments.clear(); };
  return room;
}
