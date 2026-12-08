import { randomUUID } from "node:crypto";
import { fail, storageLimits as limits } from "./room.js";

// SQLite orders text by its UTF-8 bytes, which is code point order; a plain
// JavaScript sort compares UTF-16 units and would differ past U+FFFF.
const byBytes = (a, b) => Buffer.compare(Buffer.from(a), Buffer.from(b));
const parse = text => text === null ? null : JSON.parse(text);
const quota = message => fail(507, message, "quota");
// An account's own scope is kept as "@" and its id, beside "" for the
// instance and a channel's id, as the server keeps it.
const own = scope => scope.startsWith("@");
const channelScope = scope => scope !== "" && !own(scope);

/** Best first: by score in the order asked for, then whoever got there first, then by id. */
const ranking = order => (a, b) => {
  if (a.score !== b.score) return (a.score > b.score) === (order === "desc") ? -1 : 1;
  return a.updatedAt - b.updatedAt || byBytes(a.person, b.person);
};

/** Bytes of files kept in memory, for tests and a store nobody writes to disk. */
export function memoryBlobs() {
  const kept = new Map();
  return {
    write(id, bytes) { kept.set(id, Buffer.from(bytes)); },
    read(id) { return kept.get(id) ?? null; },
    remove(id) { kept.delete(id); },
  };
}

/**
 * The shared storage of one activity as `stellarr dev` keeps it, with the
 * server's rules and limits (api/crates/server/src/activities/shared_store.rs
 * and shared_files.rs). Each call comes as the room's verdict (`storage` in
 * room.js): the room has already checked the permission, the seat or host,
 * the arguments and the rate. `""` is the instance scope, `"@"` and an
 * account's id that account's own, and any other scope a channel's id.
 *
 * `data` is what `snapshot()` returned before, and `changed` hears each
 * change so the caller can write it to disk. `blobs` keeps the bytes of files
 * by id; a file's description lives in `data` with the rest.
 */
export function createSharedStore({ data, changed = () => {}, person = id => ({ id, name: id, avatar: null }), clock = Date.now,
  blobs = memoryBlobs() } = {}) {
  let sequence = Number.isSafeInteger(data?.sequence) ? data.sequence : 0;
  const records = new Map((data?.records ?? []).map(([scope, rows]) => [scope, new Map(rows)]));
  const boards = new Map((data?.boards ?? []).map(([scope, named]) =>
    [scope, new Map(named.map(([name, rows]) => [name, new Map(rows)]))]));
  const files = new Map((data?.files ?? []).map(([scope, rows]) => [scope, new Map(rows)]));

  const total = (fn) => [...records.values()].reduce((sum, rows) => sum + fn(rows), 0);
  const recordCount = () => total(rows => rows.size);
  const recordBytes = () => total(rows => [...rows.values()].reduce((sum, row) => sum + row.bytes, 0));
  const boardCount = () => [...boards.values()].reduce((sum, named) => sum + named.size, 0);
  const shown = (key, row) => ({ key, revision: row.revision, value: parse(row.value), author: row.author, updatedAt: row.updatedAt });
  const entry = (who, row) => ({ person: person(who), score: row.score, data: parse(row.data), updatedAt: row.updatedAt });

  const allFiles = () => [...files.values()].flatMap(rows => [...rows.values()]);
  const fileShown = (id, row) => ({ id, name: row.name, type: row.type, size: row.size, author: row.author, createdAt: row.createdAt });

  function putFile({ name, type, actor }, scope, bytes) {
    const size = bytes.length;
    const all = allFiles();
    if (all.length >= limits.files) quota("This activity already keeps 10000 files.");
    if (all.reduce((sum, row) => sum + row.size, 0) + size > limits.activityFileBytes) quota("This activity's files would pass 512 MiB.");
    if (all.filter(row => row.author === actor).reduce((sum, row) => sum + row.size, 0) + size > limits.accountFileBytes)
      quota("Your files in this activity would pass 64 MiB.");
    const rows = files.get(scope) ?? new Map();
    if (channelScope(scope) && [...rows.values()].reduce((sum, row) => sum + row.size, 0) + size > limits.channelFileBytes)
      quota("This channel's files of this activity would pass 128 MiB.");
    const id = randomUUID();
    blobs.write(id, bytes);
    const row = { name, type, size, author: actor, createdAt: clock() };
    rows.set(id, row);
    files.set(scope, rows);
    changed();
    return fileShown(id, row);
  }

  function deleteFile({ file, actor, host }, scope) {
    const rows = files.get(scope);
    const row = rows?.get(file);
    // Gone already, perhaps by this very call before its answer was lost.
    if (!row) return {};
    if (row.author !== actor && !host) fail(403, "Only its author, or the host, deletes a file.", "readOnly");
    rows.delete(file);
    if (!rows.size) files.delete(scope);
    blobs.remove(file);
    changed();
    return {};
  }

  function listFiles({ after, limit }, scope) {
    const ids = [...(files.get(scope)?.keys() ?? [])].filter(id => after === undefined || id > after).sort();
    const items = ids.slice(0, limit).map(id => fileShown(id, files.get(scope).get(id)));
    return { items, next: ids.length > limit ? items[items.length - 1].id : null };
  }

  function scopeOf(verdict, channel) {
    if (verdict.scope === "instance") return "";
    // The account the room says made the call, never one a frame names.
    if (verdict.scope === "mine") return "@" + verdict.actor;
    if (verdict.scope !== "channel") fail(400, "Unknown storage call.");
    if (typeof channel !== "string" || !channel) fail(400, "This session has no channel.");
    return channel;
  }

  function setRecord({ key, value, bytes, expected, actor }, scope, heard) {
    const rows = records.get(scope) ?? new Map();
    const current = rows.get(key);
    if (expected !== undefined && (current?.revision ?? 0) !== expected) {
      // A lost acknowledgement may replay the same conditional write.
      if (current && current.previous === expected && current.value === value && current.author === actor)
        return { revision: current.revision };
      fail(409, "The record changed. Read it again.", "conflict");
    }
    // Writing again what the record already holds from the same person changes nothing.
    if (current && current.value === value && current.author === actor) return { revision: current.revision };
    if (!current && recordCount() >= limits.records) quota("This activity already holds 10000 records.");
    if (!current && channelScope(scope) && rows.size >= limits.channelRecords) quota("This channel already holds 2000 records of this activity.");
    if (!current && own(scope) && rows.size >= limits.accountRecords) quota("You already keep 2000 records of your own in this activity.");
    if (recordBytes() - (current?.bytes ?? 0) + bytes > limits.recordBytes) quota("This activity's records would pass 32 MiB.");
    const revision = ++sequence;
    const updatedAt = clock();
    rows.set(key, { revision, previous: current?.revision ?? 0, value, bytes, author: actor, updatedAt });
    records.set(scope, rows);
    changed();
    heard?.({ key, revision, deleted: false, author: actor, updatedAt });
    return { revision };
  }

  function deleteRecord({ key, expected, actor }, scope, heard) {
    const rows = records.get(scope);
    const current = rows?.get(key);
    // Gone already, perhaps by this very call before its answer was lost.
    if (!current) return {};
    if (expected !== undefined && current.revision !== expected) fail(409, "The record changed. Read it again.", "conflict");
    rows.delete(key);
    if (!rows.size) records.delete(scope);
    changed();
    heard?.({ key, revision: current.revision, deleted: true, author: actor, updatedAt: clock() });
    return {};
  }

  function listRecords({ prefix, after, limit }, scope) {
    const rows = records.get(scope) ?? new Map();
    const keys = [...rows.keys()].filter(key => key.startsWith(prefix) && (after === undefined || byBytes(key, after) > 0)).sort(byBytes);
    const items = [];
    let bytes = 0;
    for (const key of keys) {
      const row = rows.get(key);
      // A page ends at its size or at about 1 MiB of values, whichever comes first.
      if (items.length === limit || (items.length && bytes + row.bytes > limits.pageBytes))
        return { items, next: items[items.length - 1].key };
      items.push({ ...shown(key, row), bytes: row.bytes });
      bytes += row.bytes;
    }
    return { items, next: null };
  }

  function save({ board, person: who, score, data: text, keep }, scope) {
    const named = boards.get(scope) ?? new Map();
    const rows = named.get(board) ?? new Map();
    const current = rows.get(who);
    // `keep` holds the better of the two; a tie keeps the one that came first.
    if (current && keep && !(keep === "higher" ? score > current.score : score < current.score))
      return { saved: false, score: current.score, data: parse(current.data), updatedAt: current.updatedAt };
    if (current && current.score === score && current.data === text)
      return { saved: true, score, data: parse(text), updatedAt: current.updatedAt };
    if (!rows.size) {
      if (boardCount() >= limits.boards) quota("This activity already has 64 boards.");
      if (channelScope(scope) && named.size >= limits.channelBoards) quota("This channel already has 16 boards of this activity.");
    }
    if (!current && rows.size >= limits.boardEntries) quota("This board already holds 100000 entries.");
    const updatedAt = clock();
    rows.set(who, { score, data: text, updatedAt });
    named.set(board, rows);
    boards.set(scope, named);
    changed();
    return { saved: true, score, data: parse(text), updatedAt };
  }

  function ranked(board, scope, order) {
    const rows = boards.get(scope)?.get(board) ?? new Map();
    return [...rows].map(([who, row]) => ({ person: who, ...row })).sort(ranking(order));
  }

  function remove({ board, person: who }, scope) {
    const named = boards.get(scope);
    const rows = named?.get(board);
    if (!rows?.delete(who)) return {};
    if (!rows.size) named.delete(board);
    if (!named.size) boards.delete(scope);
    changed();
    return {};
  }

  return {
    /**
     * Answers one call; `channel` is the id of the room's channel, or null in
     * a personal room. `heard` hears of a record that changed, after the
     * change is kept: `{ key, revision, deleted, author, updatedAt }`, where a
     * deleted record names the revision it had.
     */
    run(verdict, channel, heard) {
      const scope = scopeOf(verdict, channel);
      if (own(scope) && verdict.call.startsWith("board")) fail(400, "Unknown storage call.");
      switch (verdict.call) {
        // A missing record or entry is `null` inside an object: hosts pass on objects only.
        case "recordGet": {
          const row = records.get(scope)?.get(verdict.key);
          return { record: row ? shown(verdict.key, row) : null };
        }
        case "recordSet": return setRecord(verdict, scope, heard);
        case "recordDelete": return deleteRecord(verdict, scope, heard);
        case "recordList": return listRecords(verdict, scope);
        case "boardSave": return save(verdict, scope);
        case "boardRemove": return remove(verdict, scope);
        case "boardTop": {
          const all = ranked(verdict.board, scope, verdict.order);
          return { total: all.length, items: all.slice(verdict.offset, verdict.offset + verdict.limit)
            .map((row, index) => ({ rank: verdict.offset + index + 1, ...entry(row.person, row) })) };
        }
        case "boardGet": {
          const all = ranked(verdict.board, scope, verdict.order);
          const index = all.findIndex(row => row.person === verdict.person);
          return { entry: index < 0 ? null : { rank: index + 1, ...entry(verdict.person, all[index]) } };
        }
        case "fileInfo": {
          const row = files.get(scope)?.get(verdict.file);
          return { file: row ? fileShown(verdict.file, row) : null };
        }
        case "fileList": return listFiles(verdict, scope);
        case "fileDelete": return deleteFile(verdict, scope);
        default: fail(400, "Unknown storage call.");
      }
    },
    /** Keeps a file's bytes on the room's verdict on `filePut`, and describes it. */
    putFile(verdict, channel, bytes) {
      if (verdict.call !== "filePut" || bytes.length !== verdict.bytes) fail(400, "Unexpected file.");
      return putFile(verdict, scopeOf(verdict, channel), bytes);
    },
    /** A file's bytes and media type on the room's verdict on `fileGet`. */
    readFile(verdict, channel) {
      if (verdict.call !== "fileGet") fail(400, "Unknown storage call.");
      const row = files.get(scopeOf(verdict, channel))?.get(verdict.file);
      const bytes = row && blobs.read(verdict.file);
      if (!bytes) fail(404, "No such file.", "notFound");
      return { bytes, type: row.type };
    },
    /** What the activity keeps, for each scope, as Cockpit shows it. */
    usage() {
      const count = scopes => {
        const kept = { records: 0, recordBytes: 0, boards: 0, entries: 0, files: 0, fileBytes: 0 };
        for (const [scope, rows] of records) if (scopes(scope)) {
          kept.records += rows.size;
          for (const row of rows.values()) kept.recordBytes += row.bytes;
        }
        for (const [scope, named] of boards) if (scopes(scope)) {
          kept.boards += named.size;
          for (const rows of named.values()) kept.entries += rows.size;
        }
        for (const [scope, rows] of files) if (scopes(scope)) {
          kept.files += rows.size;
          for (const row of rows.values()) kept.fileBytes += row.size;
        }
        return kept;
      };
      const kept = [...records.keys(), ...boards.keys(), ...files.keys()];
      return { instance: count(scope => !scope), channel: { ...count(channelScope), channels: new Set(kept.filter(channelScope)).size },
        mine: { ...count(own), accounts: new Set(kept.filter(own)).size } };
    },
    /** Deletes everything, files included. Revisions keep counting, so none is ever given twice. */
    wipe() {
      records.clear();
      boards.clear();
      for (const rows of files.values()) for (const id of rows.keys()) blobs.remove(id);
      files.clear();
      changed();
    },
    /**
     * What one scope keeps, for the simulator's tools to show: its counts,
     * the first `count` records by key, each board with its best entries (the
     * highest scores first) and the newest files. Values come as kept.
     */
    browse(scope, count = 50) {
      const rows = records.get(scope) ?? new Map();
      const named = boards.get(scope) ?? new Map();
      const kept = files.get(scope) ?? new Map();
      const keys = [...rows.keys()].sort(byBytes);
      const newest = [...kept].sort(([, a], [, b]) => b.createdAt - a.createdAt);
      return {
        records: { count: rows.size, bytes: [...rows.values()].reduce((sum, row) => sum + row.bytes, 0),
          items: keys.slice(0, count).map(key => ({ ...shown(key, rows.get(key)), author: person(rows.get(key).author), bytes: rows.get(key).bytes })) },
        boards: { count: named.size, entries: [...named.values()].reduce((sum, entries) => sum + entries.size, 0),
          items: [...named.keys()].sort(byBytes).slice(0, count).map(board => ({ name: board, entries: named.get(board).size,
            top: ranked(board, scope, "desc").slice(0, 5).map(row => entry(row.person, row)) })) },
        files: { count: kept.size, bytes: [...kept.values()].reduce((sum, row) => sum + row.size, 0),
          items: newest.slice(0, count).map(([id, row]) => ({ ...fileShown(id, row), author: person(row.author) })) },
      };
    },
    /** Plain JSON for `data`. */
    snapshot() {
      return { sequence, records: [...records].map(([scope, rows]) => [scope, [...rows]]),
        boards: [...boards].map(([scope, named]) => [scope, [...named].map(([name, rows]) => [name, [...rows]])]),
        files: [...files].map(([scope, rows]) => [scope, [...rows]]) };
    },
  };
}
