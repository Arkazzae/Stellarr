import type { AcceptedInteraction, BotIdentity, InteractionResult } from "@/ports";

/*
 * The commands this client has given and not yet seen the end of, and the
 * private notices some of them became (C.4). All of it is local: nothing is
 * stored, nobody else sees it and a reload forgets it.
 */

export type InvocationPhase =
  | { kind: "pending" }
  /** The bot said no; its reason is its own literal text, or none. */
  | { kind: "declined"; reason: string | null }
  | { kind: "timeout" }
  | { kind: "invalid" };

export interface Invocation {
  /** The interaction's id, which is what the instance and the hub call it by. */
  id: string;
  channelId: string;
  installationId: string;
  /** The command's name, without the slash. */
  name: string;
  /** The command as it was typed, with what it was given. */
  typed: string;
  bot: BotIdentity;
  /** What went into each option, as typed, to put the command back. */
  values: Readonly<Record<string, string>>;
  /** ISO 8601, when the instance took it. */
  startedAt: string;
  /** ISO 8601, when the instance gives up on the bot. */
  expiresAt: string;
  phase: InvocationPhase;
  /** It ended without an answer and goes back into the composer, once. */
  putBack: boolean;
}

export interface InvocationsState {
  items: readonly Invocation[];
  /**
   * How a command ended before the answer to the request that gave it came back,
   * which the hub is free to do. Kept, by interaction, until the line is made.
   */
  early: Readonly<Record<string, InteractionResult>>;
  /** Commands accepted, ever: a transcript that follows its reader's own sends follows these too. */
  accepted: number;
}

export type InvocationsAction =
  | { type: "accepted"; invocation: Invocation }
  | { type: "finished"; result: InteractionResult }
  | { type: "gone"; id: string }
  | { type: "dismissed"; id: string }
  | { type: "putBack"; id: string };

export const NO_INVOCATIONS: InvocationsState = { items: [], early: {}, accepted: 0 };

/** The most unmatched ends kept: they are matched within a request's round trip, so a few is plenty. */
const EARLY_LIMIT = 16;

/** What an end does to the line it belongs to. `null` removes it. */
function settled(invocation: Invocation, result: InteractionResult): Invocation | null {
  switch (result.outcome) {
    case "pending":
      return invocation;
    // The reply arrives as an ordinary message, in the line's place.
    case "answered":
      return null;
    case "declined":
      return { ...invocation, phase: { kind: "declined", reason: result.reason }, putBack: false };
    case "timeout":
      return { ...invocation, phase: { kind: "timeout" }, putBack: true };
    // A command for a bot that is not there is refused when it is given, so only a message ends this way.
    case "unavailable":
    case "invalid":
      return { ...invocation, phase: { kind: "invalid" }, putBack: true };
  }
}

export function invocationsReducer(state: InvocationsState, action: InvocationsAction): InvocationsState {
  switch (action.type) {
    case "accepted": {
      const { invocation } = action;
      const accepted = state.accepted + 1;
      const early = state.early[invocation.id];
      if (early === undefined) return { ...state, accepted, items: [...state.items, invocation] };
      const { [invocation.id]: _used, ...rest } = state.early;
      const line = settled(invocation, early);
      return { items: line === null ? state.items : [...state.items, line], early: rest, accepted };
    }
    case "finished": {
      const { result } = action;
      if (result.outcome === "pending") return state;
      const at = state.items.findIndex((item) => item.id === result.interactionId);
      if (at === -1) {
        const kept = Object.entries({ ...state.early, [result.interactionId]: result }).slice(-EARLY_LIMIT);
        return { ...state, early: Object.fromEntries(kept) };
      }
      const current = state.items[at];
      // Only a pending line ends: a second word about one that has ended changes nothing.
      if (current === undefined || current.phase.kind !== "pending") return state;
      const line = settled(current, result);
      const items = state.items.filter((_, index) => index !== at);
      return { ...state, items: line === null ? items : [...items.slice(0, at), line, ...items.slice(at)] };
    }
    case "gone":
    case "dismissed":
      return { ...state, items: state.items.filter((item) => item.id !== action.id) };
    case "putBack":
      return {
        ...state,
        items: state.items.map((item) => (item.id === action.id ? { ...item, putBack: false } : item)),
      };
  }
}

/** The line a freshly accepted command starts as. */
export function startedInvocation(
  accepted: AcceptedInteraction,
  rest: Omit<Invocation, "id" | "expiresAt" | "phase" | "putBack" | "startedAt">,
  now: Date,
): Invocation {
  return {
    ...rest,
    id: accepted.interactionId,
    startedAt: now.toISOString(),
    expiresAt: accepted.expiresAt,
    phase: { kind: "pending" },
    putBack: false,
  };
}
