import { describe, expect, it } from "vitest";

import { translateMessage, type Translator } from "@/i18n";
import { ApiError } from "@/lib/api/errors";
import { BotCommandRefusedError, type BotRefusal } from "@/ports/botCommands";

import { describeBotRefusal } from "./botCommandProblems";

const t: Translator = (key, values) => translateMessage("en", key, values);
const command = {
  options: [
    { name: "dice", description: "d", type: "string" as const, required: true },
    { name: "times", description: "n", type: "integer" as const, required: false },
  ],
};
const say = (refusal: BotRefusal) => describeBotRefusal(new BotCommandRefusedError(refusal), command, t);

describe("what a refused command says", () => {
  it("says the bot is not available", () => {
    expect(say({ reason: "unavailable" }).text).toBe("The bot is not available right now. Try again in a moment.");
  });

  it("says the wait, in the words of the limit when the instance names it", () => {
    expect(say({ reason: "wait", cause: "slow-mode", seconds: 7 }).text).toBe(
      "Slow mode is on in this channel. Try again in 7 s.",
    );
    expect(say({ reason: "wait", cause: "pending", seconds: 9 }).text).toBe(
      "This bot is still working on other commands. Try again in 9 s.",
    );
    expect(say({ reason: "wait", cause: "rate", seconds: 3 }).text).toBe("Too many commands at once. Try again in 3 s.");
    expect(say({ reason: "wait", cause: "saturated", seconds: 12 }).text).toBe(
      "This bot is busy with commands from many servers. Try again in 12 s.",
    );
    expect(say({ reason: "wait", cause: "saturated", seconds: null }).text).toBe("Wait a moment and try again.");
  });

  it("says no more than the wait when the instance does not say which limit it was", () => {
    const unnamed = say({ reason: "wait", cause: "unknown", seconds: 5 }).text;

    expect(unnamed).toBe("Wait 5 s and try again.");
    expect(unnamed).not.toMatch(/slow|many|pending/i);
    expect(say({ reason: "wait", cause: "unknown", seconds: null }).text).toBe("Wait a moment and try again.");
    expect(say({ reason: "wait", cause: "slow-mode", seconds: null }).text).toBe("Wait a moment and try again.");
  });

  it("names the option a 400 named, and says nothing of one it did not", () => {
    expect(say({ reason: "option", fields: ["args.times"] })).toEqual({
      text: "The bot did not accept the value of times. Check it and send again.",
      option: "times",
    });
    expect(say({ reason: "option", fields: ["requestId"] })).toEqual({
      text: "The bot did not accept the values. Check them and send again.",
    });
  });

  it("says a request id was reused, and that the command is gone", () => {
    expect(say({ reason: "reused" }).text).toBe("That command was already sent with other values. Send it again.");
    expect(say({ reason: "gone" }).text).toBe("This command is no longer available here.");
  });

  it("says it could not be sent for any failure that is not a refusal", () => {
    expect(describeBotRefusal(new ApiError("network", "x", 0), command, t).text).toBe(
      "The command could not be sent. Try again.",
    );
    expect(describeBotRefusal(new Error("x"), command, t).text).toBe("The command could not be sent. Try again.");
  });
});
