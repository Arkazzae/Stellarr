/*
 * Webhooks and bots: what a message they wrote says about its author. The
 * marker on the message is part of `Message`; this port is the card behind the
 * author's name, which a person's profile cannot be, since an integration is
 * not a member and nobody can look it up as one.
 */

/** What the card of a webhook or a bot says. */
export interface IntegrationCard {
  /** The author row the card was asked for. */
  id: string;
  kind: "webhook" | "bot";
  name: string;
  /** A bot's catalog slug; null for a webhook, and for a bot until its installation says. */
  slug: string | null;
  /** The operator the server's owner accepted; null for a webhook, and until the installation says. */
  operator: { name: string; url: string } | null;
  /** Whether the webhook or the installation still exists. */
  active: boolean;
  /** A bot that answers to its name in a message and to an answer to one of its own. */
  mentions: boolean;
  /** A bot that is given a channel's recent messages when it is called there. */
  readsHistory: boolean;
  /** A bot the reader can write to in private now. */
  direct: boolean;
}

export interface IntegrationsPort {
  /** The card of an author row; refuses when the reader may not see it. */
  card(authorId: string): Promise<IntegrationCard>;
}
