import { vi } from "vitest";

import type {
  AcceptedInteraction,
  BotCommand,
  BotCommandsChange,
  BotCommandsPort,
  BotInvocation,
  CallableBot,
  ChannelCommands,
  ConnectionPort,
  ConnectionStatus,
  InteractionResult,
} from "@/ports";

/** Dice's `rzut`, as the instance lists it. */
export function botCommand(overrides: Partial<BotCommand> = {}): BotCommand {
  return {
    installationId: "n4",
    bot: { name: "Dice", slug: "dice", authorId: "a-dice" },
    name: "rzut",
    description: "Roll dice, for example 2d6.",
    options: [{ name: "dice", description: "Dice expression", type: "string", required: true }],
    ...overrides,
  };
}

/** Helium, which answers to its name and reads what was said before it. */
export function callableBot(overrides: Partial<CallableBot> = {}): CallableBot {
  return {
    installationId: "n7",
    name: "Helium",
    slug: "helium",
    authorId: "a-helium",
    mentions: true,
    readsHistory: true,
    online: true,
    ...overrides,
  };
}

export const ACCEPTED: AcceptedInteraction = {
  interactionId: "q9",
  state: "pending",
  expiresAt: "2026-12-03T12:00:15Z",
  messageId: null,
};

export function finished(overrides: Partial<InteractionResult> = {}): InteractionResult {
  return {
    interactionId: "q9",
    channelId: "c1",
    conversationId: null,
    outcome: "answered",
    messageId: "m5",
    reason: null,
    kind: "command",
    sourceMessageId: null,
    bot: botCommand().bot,
    ...overrides,
  };
}

/**
 * A bot commands port that answers every call with a success and lets a test
 * play the hub: `news` says the list may have changed, `end` says a command
 * ended. A test replaces a call to make it refuse.
 */
export function fakeBotCommands(commands: readonly BotCommand[] = [], bots: readonly CallableBot[] = []) {
  const changed = new Set<{ serverId: string; handler: (change: BotCommandsChange) => void }>();
  const ended = new Set<(result: InteractionResult) => void>();
  const port = {
    list: vi.fn(async (_channelId: string, _signal?: AbortSignal): Promise<ChannelCommands> => ({ commands, bots })),
    invoke: vi.fn(
      async (_channelId: string, _invocation: BotInvocation): Promise<AcceptedInteraction> => ACCEPTED,
    ),
    interaction: vi.fn(async (_id: string): Promise<InteractionResult> => finished({ outcome: "pending", messageId: null })),
    onCommandsChanged: vi.fn((serverId: string, handler: (change: BotCommandsChange) => void) => {
      const entry = { serverId, handler };
      changed.add(entry);
      return () => changed.delete(entry);
    }),
    onCommandFinished: vi.fn((handler: (result: InteractionResult) => void) => {
      ended.add(handler);
      return () => ended.delete(handler);
    }),
  } satisfies BotCommandsPort;
  return {
    port,
    /** The hub says the list on `serverId` may have changed. */
    news(serverId = "s1", change: BotCommandsChange = "commands") {
      for (const entry of [...changed]) if (entry.serverId === serverId) entry.handler(change);
    },
    /** The hub says a command of the reader's ended. */
    end(result: InteractionResult) {
      for (const handler of [...ended]) handler(result);
    },
    /** How many are listening for news. */
    listeners: () => changed.size,
  };
}

/** A connection a test can drop and bring back. */
export function fakeConnection(initial: ConnectionStatus = "connected") {
  let status = initial;
  const listeners = new Set<() => void>();
  const connection: ConnectionPort = {
    getStatus: () => status,
    subscribe: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
  return {
    connection,
    set(next: ConnectionStatus) {
      status = next;
      for (const listener of [...listeners]) listener();
    },
  };
}

/** A wait a test steps by hand: nothing runs until `fire`, and the dice say which wait was asked for. */
export function steppedTiming(random = 0.5) {
  const timers = new Map<number, { run: () => void; milliseconds: number }>();
  let next = 1;
  const asked: number[] = [];
  return {
    timing: {
      random: () => random,
      setTimer: (run: () => void, milliseconds: number) => {
        const id = next++;
        timers.set(id, { run, milliseconds });
        asked.push(milliseconds);
        return id;
      },
      clearTimer: (id: unknown) => {
        timers.delete(id as number);
      },
    },
    /** The waits asked for, in order. */
    asked,
    /** How many are waiting. */
    waiting: () => timers.size,
    /** Lets every wait that is running end. */
    fire() {
      for (const [id, timer] of [...timers]) {
        timers.delete(id);
        timer.run();
      }
    },
  };
}
