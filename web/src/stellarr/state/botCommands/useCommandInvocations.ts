import { useCallback, useEffect, useReducer, useRef } from "react";

import {
  BotCommandRefusedError,
  type AcceptedInteraction,
  type BotCommandsPort,
  type ConnectionPort,
} from "@/ports";

import {
  invocationsReducer,
  NO_INVOCATIONS,
  startedInvocation,
  type Invocation,
} from "./invocations";

interface Options {
  port: BotCommandsPort;
  /** Tells when the socket came back, after which a command still pending is asked about. */
  connection?: ConnectionPort;
  /** The real clock unless a test fixes it. */
  now?: () => Date;
}

/** What `begin` needs to know about the command that was given, beyond what the instance answered. */
export type InvocationStart = Omit<Invocation, "id" | "expiresAt" | "phase" | "putBack" | "startedAt">;

/**
 * The commands this client gave that have not ended, and the private notices
 * some of them turned into (C.4).
 *
 * `CommandFinished` ends a line: an answer removes it (the reply is an
 * ordinary message), a decline turns it into a notice with the bot's reason,
 * and a timeout or a revocation turns it into a notice and puts the command
 * back in the composer. An end the hub reports before the request that gave
 * the command has answered is kept and applied when the line is made. After
 * the socket was down the lines still pending are asked about, since the hub
 * does not replay what it sent meanwhile.
 *
 * Nothing is stored: a reload forgets every line, and an end that comes after
 * one is not shown.
 */
export function useCommandInvocations({ port, connection, now = () => new Date() }: Options) {
  const [state, dispatch] = useReducer(invocationsReducer, NO_INVOCATIONS);
  const pending = useRef<readonly Invocation[]>([]);
  useEffect(() => {
    pending.current = state.items.filter((item) => item.phase.kind === "pending");
  }, [state.items]);

  // The ends of messages that called a bot come by the same event and are not this line's; see `useBotCalls`.
  useEffect(
    () =>
      port.onCommandFinished((result) => {
        if (result.kind === "command") dispatch({ type: "finished", result });
      }),
    [port],
  );

  // The same read serves a reconnect and a request whose answer already was an end.
  const ask = useCallback(
    (id: string): void => {
      port.interaction(id).then(
        (result) => dispatch({ type: "finished", result }),
        (error: unknown) => {
          // The row is gone: nothing more will be said about it.
          if (error instanceof BotCommandRefusedError && error.refusal.reason === "gone") {
            dispatch({ type: "gone", id });
          }
        },
      );
    },
    [port],
  );

  useEffect(() => {
    if (connection === undefined) return;
    let status = connection.getStatus();
    let connectedBefore = status === "connected";
    return connection.subscribe(() => {
      const next = connection.getStatus();
      const returned = next === "connected" && status !== "connected" && connectedBefore;
      if (next === "connected") connectedBefore = true;
      status = next;
      if (returned) for (const item of pending.current) ask(item.id);
    });
  }, [connection, ask]);

  /** A command the instance took: its line is there from now to its end. */
  const begin = useCallback(
    (accepted: AcceptedInteraction, start: InvocationStart): void => {
      dispatch({ type: "accepted", invocation: startedInvocation(accepted, start, now()) });
      // A repeat of a request can answer a state that is already an end.
      if (accepted.state !== "pending") ask(accepted.interactionId);
    },
    [now, ask],
  );

  return {
    invocations: state.items,
    /** Grows with every command taken, so a view can follow its reader's own. */
    accepted: state.accepted,
    begin,
    dismiss: useCallback((id: string) => dispatch({ type: "dismissed", id }), []),
    /** The composer took the command that was waiting to go back. */
    putBack: useCallback((id: string) => dispatch({ type: "putBack", id }), []),
  };
}
