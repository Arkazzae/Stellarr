import { useEffect, useState } from "react";

import { BotCommandRefusedError, type BotCommandsPort, type ChannelCommands, type ConnectionPort } from "@/ports";

/** How long a client waits, at most, before it reads the list again, so a server's members do not all ask at once. */
export const REREAD_WINDOW_MS = 5_000;

/** The clock and the dice of the wait; a test hands in its own so it waits for nothing. */
export interface RereadTiming {
  /** Like `Math.random`: a number from 0 up to but not including 1. */
  random(): number;
  setTimer(run: () => void, milliseconds: number): unknown;
  clearTimer(timer: unknown): void;
}

const REAL_TIMING: RereadTiming = {
  random: () => Math.random(),
  setTimer: (run, milliseconds) => window.setTimeout(run, milliseconds),
  clearTimer: (timer) => window.clearTimeout(timer as number),
};

/** A channel where nothing can be called, or whose list has not been read. */
export const NO_CHANNEL_COMMANDS: ChannelCommands = { commands: [], bots: [] };

interface Options {
  port: BotCommandsPort;
  /** The server of the open channel: the list is read again for news about this one only. */
  serverId: string;
  /** The open text channel, or null when none is. */
  channelId: string | null;
  /** Brings the list up to date after the socket was down, when news may have been missed. */
  connection?: ConnectionPort;
  timing?: RereadTiming;
}

/**
 * The bots that can be called in the open channel and their commands (C.1).
 *
 * Read when the channel opens. Read again, after a random wait of up to five
 * seconds, when the instance says that the commands of the server may have
 * changed and when the reader's own permissions or access did; the waits that
 * come while one is already running are the same wait, and news that comes
 * while a read is under way is read once more after it. Dropped when the
 * channel closes: nothing of one channel is shown in another.
 *
 * A read that fails leaves the list as it was, since a bot that vanished for a
 * moment is not a reason to hide every command; a channel the reader cannot
 * see (the instance answers 404) has nothing to call.
 */
export function useChannelCommands({
  port,
  serverId,
  channelId,
  connection,
  timing = REAL_TIMING,
}: Options): ChannelCommands {
  const [read, setRead] = useState<{ channelId: string; list: ChannelCommands } | null>(null);

  useEffect(() => {
    if (channelId === null) return;
    const channel = channelId;
    let live = true;
    let timer: unknown = null;
    let running = false;
    let again = false;
    let controller: AbortController | null = null;

    const reread = async (): Promise<void> => {
      if (running) {
        again = true;
        return;
      }
      running = true;
      try {
        do {
          again = false;
          controller = new AbortController();
          try {
            const list = await port.list(channel, controller.signal);
            if (live) setRead({ channelId: channel, list });
          } catch (error) {
            if (live && error instanceof BotCommandRefusedError && error.refusal.reason === "gone") {
              setRead({ channelId: channel, list: NO_CHANNEL_COMMANDS });
            }
            // Anything else: the list stays, and the next piece of news reads it again.
          }
        } while (again && live);
      } finally {
        running = false;
      }
    };

    const later = (): void => {
      if (timer !== null) return;
      timer = timing.setTimer(() => {
        timer = null;
        void reread();
      }, Math.floor(timing.random() * REREAD_WINDOW_MS));
    };

    void reread();
    const stopListening = port.onCommandsChanged(serverId, later);

    // The hub replays nothing it sent while the socket was down.
    let status = connection?.getStatus();
    let connectedBefore = status === "connected";
    const stopWatching = connection?.subscribe(() => {
      const next = connection.getStatus();
      if (next === "connected" && status !== "connected" && connectedBefore) later();
      if (next === "connected") connectedBefore = true;
      status = next;
    });

    return () => {
      live = false;
      stopListening();
      stopWatching?.();
      if (timer !== null) timing.clearTimer(timer);
      controller?.abort();
    };
  }, [port, serverId, channelId, connection, timing]);

  return read !== null && read.channelId === channelId ? read.list : NO_CHANNEL_COMMANDS;
}
