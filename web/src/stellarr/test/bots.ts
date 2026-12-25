import { vi } from "vitest";

import { ANSWERS, type BotApp, type BotEntry, type BotInstallation, type BotPending, type BotsPort } from "@/ports";

/** The text channels of the server the bot tests are about. */
export const BOT_CHANNELS = [
  { id: "c-games", name: "games" },
  { id: "c-general", name: "general" },
] as const;

export const DICE_CLUB = { name: "Dice Club", url: "https://dice.example" } as const;

export function botApp(overrides: Partial<BotApp> = {}): BotApp {
  return {
    id: "a-dice",
    slug: "dice",
    name: "Dice",
    description: "Roll dice in a channel.",
    author: DICE_CLUB,
    operator: DICE_CLUB,
    version: "1.0.0",
    online: true,
    enabled: true,
    permissions: [ANSWERS],
    commands: [
      {
        name: "roll",
        description: "Roll dice, for example 2d6.",
        options: [{ name: "dice", description: "Dice expression", type: "string", required: true }],
      },
    ],
    ...overrides,
  };
}

/** A bot nobody on this server has installed. */
export function availableBot(overrides: Partial<BotApp> = {}): BotEntry {
  return { app: botApp(overrides), installation: null };
}

export function installation(overrides: Partial<BotInstallation> = {}): BotInstallation {
  return {
    id: "n-1",
    permissions: [ANSWERS],
    channelIds: ["c-games"],
    messageChannelIds: [],
    version: "1.0.0",
    operator: DICE_CLUB,
    state: "active",
    pending: null,
    ...overrides,
  };
}

/** A pending revision whose limit is midday UTC, so the day it falls on does not depend on the zone the tests run in. */
export function pending(overrides: Partial<BotPending> = {}): BotPending {
  return {
    version: "1.1.0",
    difference: { kind: "consent", changes: [{ what: "command.added", command: "coin", option: null, permission: null }] },
    expiresAt: "2026-12-20T12:00:00Z",
    ...overrides,
  };
}

/** A bot installed here, in whatever state the overrides give it. */
export function installedBot(
  held: Partial<BotInstallation> = {},
  app: Partial<BotApp> = {},
): BotEntry {
  return { app: botApp(app), installation: installation(held) };
}

/**
 * A bots port that answers every call with a success. A test overrides only
 * the calls it is about.
 */
export function fakeBotsPort(overrides: Partial<BotsPort> = {}): BotsPort {
  return {
    list: vi.fn(async () => [availableBot()]),
    install: vi.fn(async () => installedBot()),
    setChannels: vi.fn(async () => installedBot()),
    accept: vi.fn(async () => installedBot()),
    uninstall: vi.fn(async () => {}),
    ...overrides,
  };
}
