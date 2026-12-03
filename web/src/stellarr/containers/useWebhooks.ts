import { useCallback, useEffect, useRef, useState } from "react";

import { WebhookRefusedError, type IssuedWebhook, type NewWebhook, type WebhookList } from "@/ports";
import { usePorts } from "@/state/hooks";

/** The refusals that say the list on screen is out of date. */
const STALE: ReadonlySet<string> = new Set(["limit", "disabled", "gone"]);

export interface Webhooks {
  /** The last list read; null until the first one arrives. */
  list: WebhookList | null;
  /** The first read failed, so there is no list to show. */
  failed: boolean;
  /** Reads the list; the one on screen stays until the new one is in. */
  load: () => void;
  create: (input: NewWebhook) => Promise<IssuedWebhook>;
  rename: (webhookId: string, name: string) => Promise<void>;
  rotate: (webhookId: string) => Promise<IssuedWebhook>;
  remove: (webhookId: string) => Promise<void>;
}

/**
 * The server's webhooks, read when their pane opens. Each change reads the
 * list again, and so does a refusal that says the list was out of date (the
 * limit was reached, webhooks were turned off, the webhook is already gone).
 *
 * The URL a create or a rotate answers with is handed to the caller and not
 * kept here.
 */
export function useWebhooks(): Webhooks {
  const { webhooks } = usePorts();
  const [list, setList] = useState<WebhookList | null>(null);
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
      const next = await webhooks.list();
      if (mounted.current && mine === reads.current) {
        setList(next);
        setFailed(false);
      }
    } catch {
      // The list on screen stays; with none, the pane offers another try.
      if (mounted.current && mine === reads.current) setFailed(true);
    }
  }, [webhooks]);

  const load = useCallback(() => void read(), [read]);

  /** Runs a change, then reads the list: a change that landed, or a refusal that outdated it. */
  const changing = useCallback(
    async <T>(change: () => Promise<T>): Promise<T> => {
      try {
        const done = await change();
        void read();
        return done;
      } catch (error) {
        if (error instanceof WebhookRefusedError && STALE.has(error.reason)) void read();
        throw error;
      }
    },
    [read],
  );

  return {
    list,
    failed,
    load,
    create: (input) => changing(() => webhooks.create(input)),
    rename: async (webhookId, name) => {
      await changing(() => webhooks.rename(webhookId, name));
    },
    rotate: (webhookId) => changing(() => webhooks.rotate(webhookId)),
    remove: (webhookId) => changing(() => webhooks.remove(webhookId)),
  };
}
