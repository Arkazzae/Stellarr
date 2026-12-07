import { fail, storageLimits as limits } from "./room.js";

// SQLite orders text by its UTF-8 bytes, which is code point order; a plain
// JavaScript sort compares UTF-16 units and would differ past U+FFFF.
const byBytes = (a, b) => Buffer.compare(Buffer.from(a), Buffer.from(b));
const parse = text => text === null ? null : JSON.parse(text);
const quota = message => fail(507, message, "quota");

/** Best first: by score in the order asked for, then whoever got there first, then by id. */
const ranking = order => (a, b) => {
  if (a.score !== b.score) return (a.score > b.score) === (order === "desc") ? -1 : 1;
  return a.updatedAt - b.updatedAt || byBytes(a.person, b.person);
};

/**
 * The shared storage of one activity as `stellarr dev` keeps it, with the
 * server's rules and limits (api/crates/server/src/activities/shared_store.rs).
 * Each call comes as the room's verdict (`storage` in room.js): the room has
 * already checked the permission, the seat or host, the arguments and the
 * rate. `""` is the instance scope; any other scope is a channel's id.
 *
 * `data` is what `snapshot()` returned before, and `changed` hears each
 * change so the caller can write it to disk.
 */
export function createSharedStore({ data, changed = () => {}, person = id => ({ id, name: id, avatar: null }), clock = Date.now } = {}) {
  let sequence = Number.isSafeInteger(data?.sequence) ? data.sequence : 0;
  const records = new Map((data?.records ?? []).map(([scope, rows]) => [scope, new Map(rows)]));
  const boards = new Map((data?.boards ?? []).map(([scope, named]) =>
    [scope, new Map(named.map(([name, rows]) => [name, new Map(rows)]))]));

  const total = (fn) => [...records.values()].reduce((sum, rows) => sum + fn(rows), 0);
  const recordCount = () => total(rows => rows.size);
  const recordBytes = () => total(rows => [...rows.values()].reduce((sum, row) => sum + row.bytes, 0));
  const boardCount = () => [...boards.values()].reduce((sum, named) => sum + named.size, 0);
  const shown = (key, row) => ({ key, revision: row.revision, value: parse(row.value), author: row.author, updatedAt: row.updatedAt });
  const entry = (who, row) => ({ person: person(who), score: row.score, data: parse(row.data), updatedAt: row.updatedAt });

  function scopeOf(verdict, channel) {
    if (verdict.scope === "instance") return "";
    if (typeof channel !== "string" || !channel) fail(400, "This session has no channel.");
    return channel;
  }

  function setRecord({ key, value, bytes, expected, actor }, scope) {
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
    if (!current && scope && rows.size >= limits.channelRecords) quota("This channel already holds 2000 records of this activity.");
    if (recordBytes() - (current?.bytes ?? 0) + bytes > limits.recordBytes) quota("This activity's records would pass 32 MiB.");
    const revision = ++sequence;
    rows.set(key, { revision, previous: current?.revision ?? 0, value, bytes, author: actor, updatedAt: clock() });
    records.set(scope, rows);
    changed();
    return { revision };
  }

  function deleteRecord({ key, expected }, scope) {
    const rows = records.get(scope);
    const current = rows?.get(key);
    // Gone already, perhaps by this very call before its answer was lost.
    if (!current) return {};
    if (expected !== undefined && current.revision !== expected) fail(409, "The record changed. Read it again.", "conflict");
    rows.delete(key);
    if (!rows.size) records.delete(scope);
    changed();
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
      if (scope && named.size >= limits.channelBoards) quota("This channel already has 16 boards of this activity.");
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
    /** Answers one call; `channel` is the id of the room's channel, or null in a personal room. */
    run(verdict, channel) {
      const scope = scopeOf(verdict, channel);
      switch (verdict.call) {
        // A missing record or entry is `null` inside an object: hosts pass on objects only.
        case "recordGet": {
          const row = records.get(scope)?.get(verdict.key);
          return { record: row ? shown(verdict.key, row) : null };
        }
        case "recordSet": return setRecord(verdict, scope);
        case "recordDelete": return deleteRecord(verdict, scope);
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
        default: fail(400, "Unknown storage call.");
      }
    },
    /** What the activity keeps, for each scope, as Cockpit shows it. */
    usage() {
      const count = scopes => {
        const kept = { records: 0, recordBytes: 0, boards: 0, entries: 0 };
        for (const [scope, rows] of records) if (scopes(scope)) {
          kept.records += rows.size;
          for (const row of rows.values()) kept.recordBytes += row.bytes;
        }
        for (const [scope, named] of boards) if (scopes(scope)) {
          kept.boards += named.size;
          for (const rows of named.values()) kept.entries += rows.size;
        }
        return kept;
      };
      const channels = new Set([...records.keys(), ...boards.keys()].filter(Boolean));
      return { instance: count(scope => !scope), channel: { ...count(scope => !!scope), channels: channels.size } };
    },
    /** Deletes everything. Revisions keep counting, so none is ever given twice. */
    wipe() {
      records.clear();
      boards.clear();
      changed();
    },
    /** Plain JSON for `data`. */
    snapshot() {
      return { sequence, records: [...records].map(([scope, rows]) => [scope, [...rows]]),
        boards: [...boards].map(([scope, named]) => [scope, [...named].map(([name, rows]) => [name, [...rows]])]) };
    },
  };
}
