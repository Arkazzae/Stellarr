/**
 * The only surface the UI may import.
 *
 * A component imports from `@/ports`, `@/components`, `@/design`, `@/state`
 * and `@/lib/format/format`. It never imports `@/lib/api`, `@/lib/realtime` or
 * `@/lib/voice`: those are transports, wired to the ports in `@/adapters`.
 */

export * from "./account";
export * from "./botCommands";
export * from "./chat";
export type * from "./desktop";
export type * from "./directory";
export * from "./discordImport";
export type * from "./encryption";
export { SERVER_PERMISSION_VALUES } from "./directory";
export type * from "./friends";
export type * from "./notificationDelivery";
export type * from "./notifications";
export type * from "./presence";
export * from "./events";
export type * from "./integrations";
export * from "./polls";
export * from "./scheduled";
export type * from "./security";
export type * from "./session";
export type * from "./soundboard";
export * from "./voice";
export * from "./webhooks";
export * from "./bots";

import type { Translator } from "@/i18n";

import type { AccountPort } from "./account";
import type { BotCommandsPort } from "./botCommands";
import type { ChatPort, MessageActionsPort, TypingPort } from "./chat";
import type { DesktopPort } from "./desktop";
import type { DirectoryPort, ServerAdminPort } from "./directory";
import type { EncryptionPort } from "./encryption";
import type { FriendsPort } from "./friends";
import type { NotificationDeliveryPort } from "./notificationDelivery";
import type { NotificationPort } from "./notifications";
import type { ConnectionPort, PresencePort } from "./presence";
import type { EventsPort } from "./events";
import type { IntegrationsPort } from "./integrations";
import type { PollsPort } from "./polls";
import type { ScheduledPort } from "./scheduled";
import type { AccountSecurityPort } from "./security";
import type { SessionPort } from "./session";
import type { SoundboardPort } from "./soundboard";
import type { VoicePort, VoiceSettingsPort } from "./voice";
import type { WebhooksPort } from "./webhooks";
import type { BotsPort } from "./bots";

/** Everything the app is wired with, assembled once in `@/adapters`. */
export interface Ports {
  /** Present only in the native client; a browser has no system autostart. */
  desktop?: DesktopPort;
  session: SessionPort;
  account: AccountPort;
  security: AccountSecurityPort;
  chat: ChatPort;
  messageActions: MessageActionsPort;
  typing: TypingPort;
  presence: PresencePort;
  connection: ConnectionPort;
  directory: DirectoryPort;
  admin: ServerAdminPort;
  friends: FriendsPort;
  encryption: EncryptionPort;
  notifications: NotificationPort;
  notificationDelivery: NotificationDeliveryPort;
  soundboard: SoundboardPort;
  /** The signed-in person's own messages waiting to go out. */
  scheduled: ScheduledPort;
  polls: PollsPort;
  events: EventsPort;
  /** The cards of the webhooks and bots that write messages. */
  integrations: IntegrationsPort;
  /** The server owner's incoming webhooks. */
  webhooks: WebhooksPort;
  /** What a channel's bots offer to be invoked, and how an invocation ends. */
  botCommands: BotCommandsPort;
  /** The bots the instance offers this server, for its owner to install and manage. */
  bots: BotsPort;
  voiceSettings: VoiceSettingsPort;
  /**
   * Created per session rather than per app: voice needs the signed-in user
   * and the RTC config that `bootstrap` returns.
   */
  createVoice(options: CreateVoiceOptions): VoicePort;
}

export interface CreateVoiceOptions {
  userId: string;
  displayName: string;
  /**
   * Words the failures the call reports. The client outlives a change of
   * language, so this answers in the language the person has when it is
   * called, not when the client was made.
   */
  translate: Translator;
}
