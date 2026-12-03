import { useCallback, useEffect, useRef, useState } from "react";

import { BotRefusedError, type BotAcceptance, type BotEntry } from "@/ports";
import { usePorts } from "@/state/hooks";

/** The refusals that say what the list on screen shows is out of date. */
const STALE: ReadonlySet<string> = new Set([
  "unavailable",
  "installed",
  "version-changed",
  "operator-changed",
  "gone",
]);

export interface Bots {
  /** The last list read; null until the first one arrives. */
  entries: BotEntry[] | null;
  /** The first read failed, so there is no list to show. */
  failed: boolean;
  /** Reads the list; the one on screen stays until the new one is in. */
  load: () => void;
  install: (appId: string, channelIds: readonly string[]) => Promise<BotEntry>;
  setChannels: (appId: string, channelIds: readonly string[]) => Promise<BotEntry>;
  accept: (appId: string, acceptance: BotAcceptance) => Promise<BotEntry>;
  uninstall: (appId: string) => Promise<void>;
}

/**
 * The bots of the server, read when their pane opens. Each change reads the
 * list again, and so does a refusal that says the list was out of date: the
 * bot was changed or taken away in the meantime, so an owner who meant to
 * accept something reads what is current before they do.
 */
export function useBots(): Bots {
  const { bots } = usePorts();
  const [entries, setEntries] = useState<BotEntry[] | null>(null);
  const [failed, setFailed] = useState(false);
  // A later read is the one that counts, whichever answers last.
  const reads = useRef(0);
  const mounted = useRef(true);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const read = useCallback(async () => {
    const mine = ++reads.current;
    try {
      const next = await bots.list();
      if (mounted.current && mine === reads.current) {
        setEntries(next);
        setFailed(false);
      }
    } catch {
      // The list on screen stays; with none, the pane offers another try.
      if (mounted.current && mine === reads.current) setFailed(true);
    }
  }, [bots]);

  const load = useCallback(() => void read(), [read]);

  /** Runs a change, then reads the list: a change that landed, or a refusal that outdated it. */
  const changing = useCallback(
    async <T>(change: () => Promise<T>): Promise<T> => {
      try {
        const done = await change();
        void read();
        return done;
      } catch (error) {
        if (error instanceof BotRefusedError && STALE.has(error.reason)) void read();
        throw error;
      }
    },
    [read],
  );

  return {
    entries,
    failed,
    load,
    install: (appId, channelIds) => changing(() => bots.install(appId, channelIds)),
    setChannels: (appId, channelIds) => changing(() => bots.setChannels(appId, channelIds)),
    accept: (appId, acceptance) => changing(() => bots.accept(appId, acceptance)),
    uninstall: (appId) => changing(() => bots.uninstall(appId)),
  };
}
