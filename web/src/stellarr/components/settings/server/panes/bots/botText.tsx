import type { MessageKey, Translator } from "@/i18n";
import { ANSWERS, DIRECT, MENTIONS, POSTS, READS, VOICE } from "@/ports";
import type { BotApp, BotChange, BotChangeWhat, BotInstallation, ManifestCommand, BotInstallationState, ManifestOptionType, BotParty } from "@/ports";

/**
 * Text that a manifest's author wrote is drawn inside a run isolated for
 * direction, so a directional character in it cannot reorder what is around
 * it. In JSX that is `<bdi>`; inside a sentence it is this.
 */
export function isolate(text: string): string {
  return `⁨${text}⁩`;
}

/** Whether two parties are the same name at the same address. */
export function sameParty(a: BotParty, b: BotParty): boolean {
  return a.name === b.name && a.url === b.url;
}

/** What each state of an installation means for the owner, and what they can do about it. */
const STATE_EXPLANATION: Readonly<Record<BotInstallationState, MessageKey>> = {
  active: "srv.bots.explain.active",
  "needs-channel": "srv.bots.explain.needsChannel",
  "awaiting-revision": "srv.bots.explain.awaitingRevision",
  "awaiting-operator": "srv.bots.explain.awaitingOperator",
};

/** The state in a sentence. A bot that answers in private works without a channel, and then there is none to speak of. */
export function stateExplanation({ state, permissions, channelIds, messageChannelIds }: BotInstallation): MessageKey {
  const channels = channelIds.length + messageChannelIds.length;
  return state === "active" && channels === 0 && permissions.includes(DIRECT)
    ? "srv.bots.explain.activeDirect"
    : STATE_EXPLANATION[state];
}

/** The state of an installation in a word or two, for the list. */
export const STATE_LABEL: Readonly<Record<BotInstallationState, MessageKey>> = {
  active: "srv.bots.state.active",
  "needs-channel": "srv.bots.state.needsChannel",
  "awaiting-revision": "srv.bots.state.awaitingRevision",
  "awaiting-operator": "srv.bots.state.awaitingOperator",
};

/**
 * What the list and the manage view say of a bot's connection: a bot the
 * instance's owner turned off is not "offline", it is off until they turn it on.
 * One that is not installed is not offered when it is disabled, so only an
 * installed one reads this way.
 */
export function connection(app: BotApp, installation: BotInstallation | null, t: Translator): string {
  if (installation !== null && !app.enabled) return t("srv.bots.disabled");
  return app.online ? t("srv.bots.online") : t("srv.bots.offline");
}

const OPTION_TYPE: Readonly<Record<ManifestOptionType, MessageKey>> = {
  string: "srv.bots.type.string",
  integer: "srv.bots.type.integer",
  boolean: "srv.bots.type.boolean",
};

export function optionTypeLabel(t: Translator, type: ManifestOptionType): string {
  return t(OPTION_TYPE[type]);
}

/** Each difference as a sentence for a person, by what differs and, for a description, what it describes. */
const CHANGE: Readonly<Record<Exclude<BotChangeWhat, "description">, MessageKey>> = {
  name: "srv.bots.change.name",
  author: "srv.bots.change.author",
  "command.added": "srv.bots.change.commandAdded",
  "command.removed": "srv.bots.change.commandRemoved",
  "option.added": "srv.bots.change.optionAdded",
  "option.removed": "srv.bots.change.optionRemoved",
  "option.type": "srv.bots.change.optionType",
  "option.required": "srv.bots.change.optionRequired",
  "permission.added": "srv.bots.change.permissionAdded",
  "permission.removed": "srv.bots.change.permissionRemoved",
  other: "srv.bots.change.other",
};

/** Whether members can call it in a channel, whichever way: what the first list of channels is for. */
export function canBeCalled(permissions: readonly string[]): boolean {
  return permissions.includes(ANSWERS) || permissions.includes(MENTIONS);
}

/** What answering a call other than a command takes, in the words every client uses. */
const CALL_PERMISSION: Readonly<Record<string, MessageKey>> = {
  [MENTIONS]: "srv.bots.permission.mentions",
  [READS]: "srv.bots.permission.history",
  [DIRECT]: "srv.bots.permission.direct",
  [VOICE]: "srv.bots.permission.voice",
};

/** Whether there is anything for `CallPermissions` to name. */
export function hasCallPermissions(permissions: readonly string[]): boolean {
  return permissions.some((name) => CALL_PERMISSION[name] !== undefined);
}

/** What a bot asks for, or has, so that members can talk to it. `slug` is what they write after the `@`. */
export function CallPermissions({
  permissions,
  slug,
  label,
  t,
}: {
  permissions: readonly string[];
  slug: string;
  label: string;
  t: Translator;
}) {
  return (
    <>
      <p className="set-note">{label}</p>
      <ul className="set-note ss-points" aria-label={label}>
        {Object.entries(CALL_PERMISSION)
          .filter(([name]) => permissions.includes(name))
          .map(([name, key]) => (
            <li key={name}>{t(key, { id: slug })}</li>
          ))}
      </ul>
    </>
  );
}

/** A permission that came or went, for the ones this client knows, in words that say what it lets the bot do. */
const PERMISSION_CHANGE: Readonly<Record<string, MessageKey>> = {
  [`permission.added ${ANSWERS}`]: "srv.bots.change.mayAnswer",
  [`permission.removed ${ANSWERS}`]: "srv.bots.change.mayNotAnswer",
  [`permission.added ${POSTS}`]: "srv.bots.change.mayPost",
  [`permission.removed ${POSTS}`]: "srv.bots.change.mayNotPost",
};

/** One difference between two revisions of the bot called `slug`, worded for a person. */
export function describeChange(t: Translator, change: BotChange, slug: string): string {
  const command = isolate(`/${change.command ?? ""}`);
  const option = isolate(change.option ?? "");
  if (change.what === "description") {
    if (change.command === null) return t("srv.bots.change.description");
    return change.option === null
      ? t("srv.bots.change.descriptionCommand", { command })
      : t("srv.bots.change.descriptionOption", { command, option });
  }
  const calls = CALL_PERMISSION[change.permission ?? ""];
  if (calls !== undefined && (change.what === "permission.added" || change.what === "permission.removed")) {
    return t(
      change.what === "permission.added" ? "srv.bots.change.permissionGained" : "srv.bots.change.permissionLost",
      { permission: t(calls, { id: slug }) },
    );
  }
  return t(PERMISSION_CHANGE[`${change.what} ${change.permission}`] ?? CHANGE[change.what], { command, option });
}

/** A name and, as a link when it is a safe one, the address that goes with it. */
export function PartyLine({ party }: { party: BotParty }) {
  return (
    <>
      <bdi>{party.name}</bdi>
      {" · "}
      {party.url.startsWith("https://") ? (
        <a href={party.url} target="_blank" rel="noreferrer noopener" className="fld-link">
          {party.url}
        </a>
      ) : (
        <span>{party.url}</span>
      )}
    </>
  );
}

/** The commands of a bot, each with its options: what a member can type. */
export function CommandList({ commands, t }: { commands: readonly ManifestCommand[]; t: Translator }) {
  return (
    <ul className="set-note" aria-label={t("srv.bots.commands")}>
      {commands.map((command) => (
        <li key={command.name}>
          <b>
            /<bdi>{command.name}</bdi>
          </b>{" "}
          <bdi>{command.description}</bdi>
          {command.options.length === 0 ? null : (
            <ul className="ss-options">
              {command.options.map((option) => (
                <li key={option.name}>
                  <bdi>{option.name}</bdi>{" "}
                  <small>
                    {optionTypeLabel(t, option.type)}
                    {", "}
                    {option.required ? t("srv.bots.option.required") : t("srv.bots.option.optional")}
                  </small>
                  {": "}
                  <bdi>{option.description}</bdi>
                </li>
              ))}
            </ul>
          )}
        </li>
      ))}
    </ul>
  );
}
