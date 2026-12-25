# Bot contract v1

*Status: confirmed on 2026-12-03 and implemented. Checked against `main` at `d53ac430` (2026-12-02) before the implementation, and corrected against the implementation on 2026-12-03 ([As built](#as-built-2026-12-03)). Messages a bot posts of its own accord were added on 2026-12-25 and await the owner's confirmation ([Proposed on 2026-12-25](#proposed-on-2026-12-25)).* This document defines the contract between a Stellarr instance, a server owner and an external bot. The [activity contract](CONTRACT.md) covers the browser SDK and points here for external bots. The [incoming webhook contract](WEBHOOK-CONTRACT.md) covers channel webhooks and defines the integration-authored message a bot reply is.

> Statements carry a status where it matters. Every one from before 2026-12-25 is **Decided**: chosen in the reviews of 2026-11-27, 2026-12-02 and 2026-12-03, or marked Proposed until the last of them confirmed it. What was added on 2026-12-25 is marked **Proposed**: it is implemented as written and no review has confirmed it. Nothing is Open. A named *Alternative* is the option not taken, kept for its reason. Unmarked text is carried over from the original proposal. A statement marked *Implemented* was settled by the implementation where the reviews had said nothing: it describes what the code does and was put to no review. [Section 9](#9-changes-from-the-first-draft) maps every change to its reason.

## 1. Who runs what

| Participant | Responsibility |
| --- | --- |
| Instance owner | Admits the bot to *Cockpit → Bots*, records its operator, reviews its commands and requested access, and can disable it across the instance. |
| Server owner | Browses admitted bots under *Server settings → Integrations → Bots*, reviews what leaves the server and what the bot may post, selects text channels for each, installs the bot and can remove it. |
| Server member | Invokes a command in an eligible channel and sees the bot's attributed reply there. |
| Bot operator | Hosts the process, its dependencies, secrets and any application state. This can be the author or a self-hosting instance owner. |
| Stellarr instance | Owns the catalog, installation records, channel permissions, command dispatch, message history and audit trail. |

A catalog entry gets an instance-assigned `appId`. A server installation gets a fresh `installationId` and an author row for its replies ([webhook contract, section 2](WEBHOOK-CONTRACT.md#2-integration-authored-messages)). There is at most one current installation per `(serverId, appId)`. A single process can serve many installations over one connection to the instance. A process serving several instances opens a separately authenticated connection to each.

Installing a bot creates a grant in Stellarr. The operator deploys its code independently, for example as a sibling container on the same VPS. The bot communicates over the public bot protocol and requires neither the Stellarr data volume nor access to the container engine. An approved manifest describes the data and actions Stellarr permits. The operator can change the code behind it, so the operator's identity is part of the approval decision.

## 2. What the owners approve

The author supplies a UTF-8 JSON manifest named `stellarr.bot.json`. The instance owner imports it into Cockpit and pairs the runtime once. Server owners can then install the paired application without handling credentials or deploying software.

```json
{
  "protocol": 1,
  "id": "dice",
  "version": "1.0.0",
  "name": "Dice",
  "description": "Roll dice in a selected channel.",
  "author": { "name": "Dice Club", "url": "https://dice.example" },
  "permissions": ["commands.respond"],
  "commands": [
    {
      "name": "rzut",
      "description": "Roll dice, for example 2d6.",
      "options": [
        { "name": "dice", "description": "Dice expression", "type": "string", "required": true }
      ]
    }
  ]
}
```

- All fields shown are required. An argument-free command uses `"options": []`. The file is limited to 64 KiB. Reject duplicate JSON keys, unknown fields, unsupported protocol versions, permissions and option types before admission. `permissions` names at least one permission and nothing twice: `commands.respond`, `messages.send` (*Proposed*, *Messages of its own* below) or both. Until 2026-12-25 it held `commands.respond` and nothing else (*Implemented*). The file limit binds before the other bounds do: 32 commands of 8 options, every description at its bound, come to about 95 KiB.
- `id` is a stable slug unique in the instance bot catalog. Slugs and command/option names match `^[a-z][a-z0-9-]{0,31}$`. Names are unique inside their containing command list or option list. `version` uses SemVer. Cockpit binds each approved version to the SHA-256 digest of the submitted bytes. Resubmitting identical bytes is idempotent. That holds for the current revision (*Implemented*): its bytes sent again change nothing, and the bytes of an older revision are refused as a version that is not higher. Reusing a version with a different digest is rejected. **A new version has higher SemVer precedence than the approved one (*Decided*),** as an activity update does. A faulty release is replaced by a higher version, never by going back to a lower one.
- Bot and author names are nonblank, up to 64 UTF-8 bytes. Descriptions are nonblank, up to 240 UTF-8 bytes. The author URL is an HTTPS link shown to both owners. It is informational and carries no credentials. It follows the rule of the activity manifest's `author.url` (`activities/mod.rs`, `author_url`): `https://`, a lowercase DNS host without a port, printable ASCII after it, at most 2,048 bytes. The operator's URL recorded in Cockpit follows the same rule.
- **Text in a manifest (*Decided*).** No name or description holds a control character (U+0000–U+001F, U+007F–U+009F). The client draws each one, and a decline's reason, in a run isolated for direction, so directional characters in it cannot reorder the text beside it.
- **Author and operator (*Decided*).** The manifest names who wrote the bot (`author`; the first draft called this field `operator`). Who runs the worker is not something the author can state, since section 1 allows the instance owner to self-host it. The instance owner records the operator's name and HTTPS URL in Cockpit at admission, prefilled from `author`, and the install screen shows both when they differ. *Alternative:* keep `operator` in the manifest and accept that a self-hosted bot shows its author as the recipient of the data.
- With `commands.respond`, declare 1–32 commands, each with up to 8 named options. Without it `commands` is an empty list (*Proposed*). Option types are `string` (up to 512 UTF-8 bytes), `integer` (JSON safe integer) and `boolean`. The instance rejects missing required values, unexpected arguments and wrong types before dispatch. Omitted optional values are absent from the arguments object.
- **String values (*Decided*).** A `string` value is trimmed of Unicode white space at both ends, as a message is. What is left is 1–512 UTF-8 bytes without control characters. A value that is empty after trimming counts as omitted: a required option refuses it and an optional one is absent. Directional characters pass as typed.
- The capability `commands.respond` delivers an explicitly invoked command and authorizes one plain-text reply in its channel. The install screen shows the author, the operator, commands, fields sent (section 4), reply visibility and selected channels. Channel selection starts empty. A new installation requires at least one existing text channel on that server.
- **Messages of its own (*Proposed*).** The capability `messages.send` lets a bot post a message nobody asked for, in the channels the server owner chooses for that. It is a permission of its own, so a bot that has only `commands.respond` still cannot, and an owner who approved a bot that answers has not approved one that posts. The channels for it are a selection of their own, apart from the channels commands work in: neither gives the other, both start empty, and an installation needs at least one channel of either kind. A bot that only posts has `"permissions": ["messages.send"]` and `"commands": []`. Cockpit's review and the server owner's install screen say in words what it allows: messages without a question, in the chosen channels, at most 30 a minute, labelled as a bot's, that notify nobody. **What it discloses** is the identifiers of the installation and of the channels chosen for it, and nothing else: no names, no server, no other channels, nothing that is said in them and nothing of who reads them. *Alternative:* one selection of channels for both, which makes a channel a member may use `/rzut` in one the bot may fill by itself.
- **Localization (*Decided*).** The manifest carries one name and one description per item, and command names are ASCII. The language is the author's choice: the instance ships English, Polish and German language packs (`locales/*.json`), and v1 translates nothing a manifest says.
- **Bounds (*Decided*).** The bounds above stand: an `id` of 32 characters, a name of 64 UTF-8 bytes (80 until 2026-12-03), a description of 240. They are tighter than the activity manifest's (100, 240 and 4,000), because a command list shows each in one line. The bot's name becomes the `DisplayName` of its author row. An account's display name holds at most 64 UTF-16 units (`accounts/register.rs`), and 64 UTF-8 bytes never come to more units than that, so an author row's name is no longer than a person's can be. The author's name has the bound of the activity manifest's `author.name`.
- **Import (*Decided*).** In v1 the instance owner imports a manifest file in *Cockpit → Bots*. Discovery from a GitHub repository is deferred to [Appendix A](#appendix-a-publishing-bots-in-stellarractivities-deferred).
- **Evolution (*Decided*).** An instance refuses a manifest with a field it does not know, so the owners approve exactly what the file says. A field added to this format later is therefore a new `protocol` number, never an addition inside `1`. A permission is a value and not a field (*Proposed*): `messages.send` came inside `1`, and an instance from before it refuses the manifest that names it, as it refuses every permission it does not know. The bot then cannot be admitted there, which is the right answer for one that only posts. The wire protocol of section 5 evolves the other way, by ignoring what is unknown.
- **Checking a manifest (*Decided*).** The `stellarr` CLI gets `stellarr bot validate <file>`, which applies the rules of this section and names each violation. The instance and the CLI are held to one fixture (`sdk/test/fixtures/bot-manifest-parity.json`), duplicate keys included, as the activity manifest is held to `manifest-parity.json`.

## 3. Approval, updates and revocation

| Action | Effect |
| --- | --- |
| Admit and pair | The instance owner reviews the manifest, records the operator and generates a credential for this application on this instance. The first authenticated worker connection completes pairing. The enabled entry then appears in the catalog and remains visible with an offline status during subsequent disconnects. |
| Install or edit | Only the current server owner can grant access and select channels. Repeating the same install returns the existing installation. Changing channels is an explicit edit, of either selection or both. Newly created channels are excluded until selected. |
| Approve an update | Cockpit presents the differences. A change confined to display names, descriptions, the author's details or the version applies to every installation at once. A removed command stops being callable at once and needs no consent, and an update that does nothing else moves every installation to the new revision. Any other change to the manifest (permissions, an added command, an added or removed option, a changed type or requiredness) leaves each installation on the revision its server owner accepted: it keeps working with that revision's commands, each in that revision's shape, until the owner accepts the new revision or removes the installation, or until the limit under *Pinned revisions* runs out. A change of the recorded operator is not pinned and suspends instead (*A changed operator*). |
| Remove a channel or uninstall | Invalidate pending interactions in the affected scope. Nothing more is posted there from that commit on. Uninstall also retires the installation's author row. Reinstall creates a new installation ID and a new author row. Historical replies keep their author and bot label. |
| Disable or remove in Cockpit | Disable hides the entry from new installs, closes its connection with 4403 and invalidates all pending interactions while preserving grants. A worker that connects while the entry is disabled is closed with 4403 again and keeps trying once a minute (section 5), so re-enabling needs nothing from the operator. Re-enable permits fresh commands under still-valid grants. Removal revokes the credential, closes the connection with 4401 and retires all installations. |

- **Pinned revisions (*Decided*).** An installation records the manifest version its owner accepted. The instance validates and dispatches against that version and sends it as `manifestVersion`, so the worker keeps handlers for every version still installed. The differences in the update row are computed per installation, between the revision it is pinned to and the newly approved one, so an installation several versions behind is asked once for everything that changed. The instance keeps a superseded revision while an installation is pinned to it. **A superseded revision stays supported for a number of days that the instance owner sets in Cockpit, 30 by default (*Decided*).** The setting takes 1 to 365 days (*Implemented*). The count starts when the newer revision is approved. When it runs out, the installation exposes no command and is shown to its owner as waiting for the newer revision; accepting it restores the commands. The `ready` frame carries the limit as `revisionGraceDays` (*Decided*), so an author knows how long this instance needs the old handlers. A change of the setting applies at once to counts already running, and a worker reads the new value in its next `ready`. With several revisions in between, a superseded revision's count starts when the first newer one was approved: 1.0.0 runs out 30 days after 1.1.0 was approved, whatever was approved later. When a limit runs out the instance sends `ChannelCommandsChanged` (C.1). **Options are pinned without exception (*Decided*, revised 2026-12-02):** an installation pinned to a revision that has an option keeps sending it after a newer revision drops it, so `manifestVersion` always names the exact shape of the arguments. The previous revision let a removed option stop at once, which gave an installation that had not accepted the rest of the update arguments no revision describes. **The worker is told which revisions to serve (*Decided*):** `ready` lists them and `revisions.changed` follows when the list changes (section 5). **Order of release (*Decided*):** the operator deploys a worker that handles the new revision before the instance owner approves it, because from the approval on an installation that accepts is dispatched in the new shape. Cockpit's approval screen says so. *Alternative (the first draft):* suspend every installation until its owner accepts, which turns an added optional argument into an outage on every server, and makes `manifestVersion` on the wire redundant.
- **The permission to post, over revisions (*Proposed*).** An installation may post while the revision its owner accepted **and** the current one both have `messages.send`. An update that adds it is a change that needs consent, so an installation on the older revision cannot post until its owner accepts the new one, and then still nowhere until that owner chooses channels. An update that withdraws it stops every installation at once, as a removed command does, whichever revision each is on; the update as a whole still waits for consent, as any change of the permissions does. An installation that accepts a revision without the permission loses the channels chosen for it, so that a later revision cannot bring them back unseen. A suspended installation posts nothing: one that waits for an operator, or for a revision whose limit ran out.
- **A changed operator (*Decided*).** A change of the recorded operator suspends every installation of the bot at once. It is not pinned: one connection serves every installation, so a pinned installation would send its arguments to a worker whose operator its owner never approved. A suspended installation exposes no command and dispatches nothing, its pending interactions are invalid from that commit on, and it is shown to its owner as waiting for the new operator. Accepting the operator restores what the installation's pinned revision still exposes. The suspension takes effect with no period of grace, and the day count under *Pinned revisions* keeps running through it, so a revision whose limit ran out meanwhile still has to be accepted. **What counts as a change (*Decided*):** an installation records the operator its owner accepted, as it records the manifest version. Any edit of the recorded name or URL counts as a change, and Cockpit states how many installations the edit suspends before it saves. An edit back to the operator an installation accepted resumes that installation without a new acceptance. *Alternative:* a separate correction edit that suspends nothing, which lets a real hand-over be recorded as a correction. **The change also rotates the credential (*Decided*):** saving it invalidates the old token and closes its connection, as a rotation does (section 5), and Cockpit shows the new credential once for the instance owner to hand to the new operator. Otherwise the previous operator's token would still open the gateway after owners had accepted the new one. An edit back to an earlier operator rotates as well.
- **Empty channel selection (*Decided*).** When the last selected channel is deleted or deselected the installation stays, exposes no command and is shown to the owner as needing a channel. It is not uninstalled, so its author row and accepted revision survive.
- **Who may manage (*Decided*).** The current server owner only. Holding `manageServer` does not grant it. The same holds for webhooks.
- **Second step (*Decided*).** Generating or rotating the credential, admitting, changing the recorded operator, disabling and removing in Cockpit, and installing or accepting a revision or a new operator on a server require a fresh second step under the active MFA policy. In Cockpit this is what installing and managing an activity already require (`bind_then_gate(.., true)`, which asks for `FreshInstanceOwner`). A server owner's action asks as the ownership hand-over does, with `fresh::require` in the handler (`administration/ownership.rs`). *Alternative:* no second step for the actions on a server. **Editing the channels a bot posts in asks for none (*Proposed*)**, as editing the channels of its commands does not: the owner accepted the capability with a second step, and the edit places it. *Alternative:* ask when a channel is added, as creating a webhook does ([webhook contract, section 3](WEBHOOK-CONTRACT.md#3-granting-access)).

Server deletion has the effect of uninstalling every bot there. Ownership transfer gives the new server owner management of existing grants. A channel has no foreign key to its server and deletes cascade through triggers in `database/schema.sql`; the installation, channel-grant and interaction tables need the same triggers. `schema.sql` is the baseline of a new database and is no longer added to: the tables and their triggers are a new entry in `MIGRATIONS` (`database/schema.rs`), applied once per database under `user_version`.

Audit records identify the actor, application, installation where applicable, revision, action and changed channel or permission grants. Cockpit actions are recorded as the panel's other changes are: `panel::record` writes a line with the action `operator` to the audit of the instance's own server (`ServerAuditEntries`). `OperatorAuditEntries` is written by the CLI alone and is not used here. Installing, editing channels, accepting a revision or a new operator and uninstalling go to the audit of the server concerned, with the acting member. Command arguments and credentials are excluded from these records. The channels a bot may post in are recorded beside the channels of its commands, under a field of their own (*Proposed*). What it posts is not: the message is in the channel, under the bot's name, and a line for each would bury the others.

Restoring a backup restores the catalog and the installations it contains, including ones revoked since. **The restore revokes every bot credential in the copy (*Decided*).** The step that already ends sessions after a restore (`auth/restore.rs`) clears each verifier and deletes every interaction row, so no bot connects until the instance owner generates a new credential in Cockpit and hands it over. Disabling the bots would not be enough: re-enabling would bring back a token rotated since the backup, a hand-over to a new operator included. Accepted revisions and accepted operators come back as the copy has them. So do the channels a bot may post in, as those of its commands do (*Proposed*): no bot connects before the instance owner generates its credential, which is when to look at them. The keys of what it posted are deleted with the interaction rows, because the messages they stand for may not be in the copy.

## 4. Dispatch and reply

1. The member selects a command in a server text channel. The picker shows the bot name and unique catalog slug when two apps declare the same command. Invocation addresses `installationId + command`. The instance derives the actor from the member session. A typed command with an ambiguous name requires a selection. A name shared with one of the client's own commands requires one too (*Decided*, *Client surface* below). Ordinary chat messages do not generate bot events.
2. Before exposing the command, dispatching it, and committing a reply, Stellarr checks the enabled app, current installation, accepted revision and accepted operator, selected channel, the member's effective `viewChannel` and `sendMessages` in that channel, and that the member's account is enabled and not held for security recovery. The account's state is named because a reply commits without the invoker's session, as a scheduled message does (`scheduled/store.rs`, `author_may_post`). **The bot holds no permissions of its own (*Decided*).** The server owner's channel selection is the bot's grant, and the reply is admitted on the invoker's `sendMessages`. A private channel therefore needs only to be selected, and there is no state in which a selected channel refuses the bot's reply. *Alternative (the first draft):* a service identity subject to the base role and section/channel overrides, which today requires an enabled server member ([webhook contract, section 2](WEBHOOK-CONTRACT.md#2-integration-authored-messages)).
3. The runtime gets the IDs, command name, typed arguments and expiry shown below. **The actor ID (*Decided*)** is opaque and stable within that installation: the instance derives it as HMAC-SHA-256 of the member's account ID under a random key created with the installation, and sends the first 128 bits in base64url. The account ID itself is never sent. A reinstall has a new key, so the same member gets a new actor ID there, and two installations cannot match their actors. `serverId` and `channelId` are the instance's own IDs, the ones the web client has in its addresses. *Alternative:* send the account ID, which every ID on the instance is today and which an activity's participant list sends (`activities/live.rs`); it lets the operators of two bots join their records. The member's profile, role list, other messages, DMs and voice data are outside this event. Submitting a command discloses its arguments to the displayed operator.
4. The only valid destination for a reply is the original channel, derived by Stellarr from the interaction. The reply is an integration-authored message ([webhook contract, section 2](WEBHOOK-CONTRACT.md#2-integration-authored-messages)): the instance assigns authorship to the installation's author row, labels it as a bot and applies normal channel visibility to the stored message. Reply text cannot trigger mentions, embeds or attachment fetches. That covers the words that call on a whole channel: the reply's `GroupMention` is stored as 0 whatever the invoker holds, so `@everyone`, `@here` and their Polish forms are plain text. It also covers a reply that is only a GIPHY page link, which shows as a link. The reply answers no message and carries no `replyTo`. Success appears to channel members. Unavailability, denial, a decline by the bot and timeout are reported privately to the caller.
5. **Invoker attribution (*Decided*).** The bot never learns who the actor is, and audit records exclude arguments, so the instance attributes the reply itself: the stored message records the invoking member and the command name, and the client shows "*member* used `/rzut`" above the reply. Without this, a command that echoes its argument lets a member post through the bot anonymously. **The arguments are neither shown nor stored (*Decided*):** the line names the member and the command only, so what was typed stays out of history and backups.
6. **Slow mode (*Decided*, revised 2026-12-02).** An accepted invocation counts as the invoker's post for the channel's slow mode: it is refused while they must wait and it records their post time, with the same exemption for `manageChannels`. The post-time trigger fires on a stored message and names its author, so the acceptance transaction writes the invoker's post time itself. Slow mode is counted per author, so otherwise a member bypasses it through the bot. **An interaction that ends without a message gives the time back:** a decline, a timeout or an invalidation restores the post time the acceptance replaced, in the transaction that ends the interaction, provided the stored time is still the one the acceptance wrote. Slow mode reaches six hours (`channels/names.rs`), and a misspelt argument would otherwise cost the member that long. While the interaction is pending the member's ordinary post is refused as after any post, so a command cannot be used to send a second message. *Alternatives:* charge every accepted invocation whatever its end, as the previous revision did; or rely on the invocation rate limits in section 5 alone.
7. **The reply as a message (*Decided*).** Members reply to it, react to it and open its thread as with any message, under the same permissions, and `manageMessages` pins and deletes it. The invoker may delete it too, as the author of a message may: the line above it names them, and it counted as their post. Nobody edits it. C.6 has the client's side.

**Revocation.** Authorization is checked in the transaction that accepts an invocation and again in the transaction that stores the reply (*Decided*). SQLite has one writer (the pool keeps a single writer connection, `database/mod.rs`), so a reply commit is ordered against every change to membership, roles, overrides and grants: after a revocation commits, no reply commits in the revoked scope. A member's post now goes through `PostQueue` (`messages/post/batch.rs`), which stores up to four waiting posts in one transaction, each under its own savepoint. That leaves the ordering as it was. A reply has to mark its interaction answered in the transaction that stores the message, so it takes a write of its own and does not join the queue (*Decided*). A previously committed message stays in history. Arguments already sent to the operator cannot be recalled, and a revocation that commits between the acceptance transaction and the socket write does not stop that one frame.

Uninstalling, deselecting or deleting the channel, disabling the app, changing its recorded operator and rotating its credential mark the affected pending interactions invalid in the same transaction, and restoring the grant never revives them. **Changes to membership, roles and overrides invalidate at once (*Decided*):** an interaction whose invoker loses access is invalid from that commit on, and restoring the access inside the 15-second window does not revive it.

**Mechanism (*Decided*, revised 2026-12-02).** The instance already journals every change that can alter what a connection may see. `RealtimeChanges` (`database/realtime_changes.sql`, since `8c6c6008`) is written by triggers on `Users`, `ServerMembers`, `ServerMemberRoles`, `ServerRoles`, `PermissionOverrides`, `MemberPermissionOverrides` and `Channels`, among others. Each row has a kind, a subject, a server and a sequence number that never goes back, and stays for at least ten minutes. The triggers make the rule hold whichever code makes the change. An interaction records the journal's highest sequence number at acceptance. It is invalid once a later row names its server (`member`, `role`, `base-role`, `access`, `channel`) or names the invoker's account (`user`). A row whose subject is a member (`member`, for membership and assigned roles, and `access` for a member's own override) counts only when that member is the invoker: somebody else joining, leaving or getting a role takes nothing from them, and otherwise each person who joined a busy server would end every command pending there. Rows of the kinds `session`, `instance` and `policy` do not count. A change of access on a server therefore invalidates every interaction pending there, including those it did not affect; their callers get the private notice of C.4, which says so in neutral words, and invoke again.

Three places apply the rule, each in the transaction that ends the interaction (section 5). The reply's commit looks at the journal and runs the checks of point 2 again, as a scheduled message's send does. The watcher that already wakes on each committed journal row (`realtime/watcher.rs`) marks the affected rows `invalid` and tells their callers. It sleeps while no client is connected, so the other two never rely on it. The timer at expiry looks at the journal before it calls the end a timeout. A decline's commit is a fourth place (*Implemented*): it looks at the journal as a reply's does, so a decline that arrives after access changed ends the row `invalid` and its reason is not kept. The first of them to run settles the row, so a revoked interaction is never reported, or counted, as a timeout. The journal lacks one input of point 2, `Users.SecurityRecoveryRequired`, and the migration adds its trigger. `Sections` has no trigger and needs none: a section holds no access of its own (`Id`, `ServerId`, `Name`, `Position`), it reaches a channel only through `Channels.SectionId` and the overrides that target it, both journaled, and it is deleted only when no channel is in it (`channels/section.rs`). *Alternatives:* a counter per server raised by triggers of its own, the previous revision, which repeats the journal and cannot tell one member's change from another's; or re-evaluate the pending interactions in every access mutation (the call sites `voice::enforce` has). That invalidates only the affected ones, and the list of call sites has to be kept complete by hand.

**Client surface ([Appendix C](#appendix-c-client-surface)).** The web client has a command list since `835110bd`. A registry (`web/src/stellarr/components/room/composer/commandRegistry.ts`) holds the client's own commands, twelve at `d53ac430`: file, poll, event, gif, voice, schedule, code, spoiler, pinned, status, kick and ban. The composer's plus opens the list, and so does a slash at the start of the draft. A command with arguments takes the field, one chip per argument, of kind `text` or `person`. Every entry opens something the client already does, and none is sent to the server as a command.

This contract fixes the semantics. Appendix C has the routes, the events and the way bot commands enter that registry.

**Names shared with the client's own commands (*Decided*).** A built-in command answers to its name in the reader's language and to its English name, compared without case and without diacritics. A manifest's ASCII name can therefore match one (`status`, `code`, `kod`, `wyrzuc`), and which names match depends on the reader's language. A typed name matches a command when it equals the command's name or its English name after that folding (`namesCommand`). The list's looser search, by prefix, substring and letters in order, only orders what is offered. A typed name that matches more than one command, built-in or a bot's, runs nothing by itself: the list shows every match, a bot's under the bot's name and slug, and the member picks one. No manifest is refused for its names, so a language pack or a built-in command added later cannot break an admitted bot.

A slash word that finds no command is sent as typed, so a client released before bot commands sends `/rzut 2d6` as an ordinary message. A bot that has just lost its connection keeps its commands in the list for 30 seconds, so a restart does not turn a command typed at that moment into a message the channel reads (C.1).

## 5. Runtime wire protocol

The bot opens `wss://<instance>/hubs/bots` with WebSocket subprotocol `stellarr.bot.v1` and the HTTP upgrade header `Authorization: Bearer <bot-token>`. Outbound connection from the runtime lets an operator run behind NAT. The instance never connects to a URL supplied in the manifest.

- **Path (*Decided*).** The bundled Nginx forwards WebSocket upgrades only under `/hubs/`; its `/api/` location is plain HTTP and clears `Connection`. The first draft's `/api/bots/gateway` would need a new proxy location in Nginx and in every operator's own reverse proxy. *Alternative:* keep that path and add the location.
- **No Origin (*Decided*).** The member hub at `/hubs/app` refuses an upgrade without an allowed `Origin`. The bot endpoint is a separate mount: it authenticates by the bearer credential alone, takes no cookies and ignores `Origin`. A browser page cannot set `Authorization` on a WebSocket upgrade, so the credential requirement already keeps pages out.
- **Liveness (*Decided*, revised 2026-12-02).** The instance sends `{"type":"ping"}` when it has sent nothing for 20 seconds, and the bot answers each with `{"type":"pong"}`. The instance closes a connection from which no frame has arrived for 45 seconds, with 1001. The bot treats a connection on which nothing has arrived for twice `pingIntervalMs` as lost and reconnects. The times are the member hub's and fit the proxy's 75-second read timeout. The exchange is in frames because a WebSocket client built on the browser's interface answers a protocol Ping by itself and shows it to no code (measured with Node 24.17's own `WebSocket`), so a worker on such a client could not tell a dead connection. The member hub sends a JSON keep-alive beside its protocol Ping (`hub/config.rs`). Protocol Pings may still be sent and count for nothing. *Alternative:* protocol Ping and Pong only, the previous revision, which needs a WebSocket library that exposes them.
- **Scheme (*Decided* on 2026-12-03).** The address is `wss://`. The SDK also accepts `ws://` when the worker sets `allowPlaintext: true`, and then only for a loopback address, a private address or a host name of one label: the sibling container of section 1 reaches the instance's own port inside the VPS, where no certificate matches the name. For an instance whose certificate no public authority signed, the SDK takes that certificate or its authority (`ca`). It has no switch that turns verification off. The gateway does not look at the scheme, since TLS ends at the proxy. `wss://` alone would send a sibling container out through the public address and leave an instance on a bare address or a self-signed certificate without bots. **The bundled Nginx (*Implemented*)** redirects plain HTTP to HTTPS and makes one exception for this route: a request for exactly `/hubs/bots`, from a peer on a private address that is not listed in `STELLARR_TRUSTED_PROXIES`, is served as it came. A listed proxy is a proxy and not a worker, and the container's own loopback counts as one, so both get the redirect unless they say the request was HTTPS. The peer's address is no hard boundary: where Docker puts its own proxy in between, an outside client of a published port can look private, which is why the default Compose file publishes the plain port on the host's loopback only. The SDK takes the instance as `http://` under the same rule as `ws://`.
- **Mount.** The member hub's crate fixes its subprotocol (`stellarr.v1`, `hub/native.rs`), speaks the hub's own invocation protocol and writes an empty close reason. The gateway is therefore a mount of its own on the WebSocket crate, or the hub with the subprotocol made a parameter. It is the first route on the instance that reads an incoming `Authorization` header.

The instance generates an opaque high-entropy credential, shows it to the instance owner once and stores only its verifier. The owner provisions the bot operator through a private channel. The SDK verifies the instance's TLS identity, sends the credential only to the configured origin and rejects redirects. The credential is valid exclusively on the bot gateway. Rotation immediately invalidates the old token, its connection and outstanding interactions. A change of the recorded operator is a rotation too (section 3). The ordinary chat client and server installation flow never receive this credential.

One authenticated connection per `appId` per instance is active at a time. **A newer connection supersedes the older one (*Decided*):** the instance accepts it and closes the old socket with code 4001 (`superseded`). A restarted worker is therefore never locked out by a half-open socket that the pings have not yet detected, and a rolling deploy needs no gap. The SDK treats 4001 as terminal and does not reconnect, so two misconfigured workers cannot take the slot from each other in a loop. *Alternative (the first draft):* refuse the additional connection with HTTP 409, which then has to be specified as retryable, and which still locks out a restarted worker. The server releases the slot on disconnect. The SDK reconnects after transport loss with bounded exponential backoff and jitter. Authentication failures require operator intervention.

**What supersession leaves (*Decided*).** A supervisor that restarts an exited worker would continue the loop one level up. The SDK therefore reports 4001 through `bot.closed` (section 6) and names the cause in its log, so the worker can exit with a status its supervisor does not restart, and the operator's instructions say to run one worker per credential. A connection that would supersede one accepted less than 5 seconds before is closed with 1013 instead, which bounds what such a loop costs the instance. Interactions pending on the superseded connection stay pending. They are not sent again; a worker that still holds an ID can answer it over the new connection, and the rest time out.

**Refusals and close codes (*Decided*, revised 2026-12-02).** An upgrade without a well-formed `Authorization: Bearer` header answers HTTP 401. Well-formed is one `Authorization` header that holds `Bearer` in any letter case, one space and a token of 1 to 256 visible ASCII characters (*Implemented*). An upgrade that does not offer `stellarr.bot.v1` answers 400. An upgrade whose token is unknown, revoked or rotated is completed and closed at once with 4401, and one for a disabled application with 4403; neither gets a `ready`. The reason is the client: one built on the browser's interface reports a failed upgrade as an error without its status (Node 24.17's own `WebSocket` gives an empty error and close code 1006 for a 401), so a worker could not tell a wrong token from a network fault and would retry it for ever.

| Code | Meaning | The SDK |
| --- | --- | --- |
| 1001 | No frame from the bot for 45 seconds | Reconnects. |
| 1002, 1009 | An unreadable envelope, an unknown frame type or a binary message; an oversized message | Logs it and reconnects with backoff. |
| 1007 | A text message that is not UTF-8 (*Implemented*): the WebSocket crate's own code for it | Reconnects with backoff. |
| 1011 | A fault inside the instance (*Implemented*) | Reconnects with backoff. |
| 1012 | The instance is restarting, the code the hub sends on shutdown (`hub/native.rs`) | Reconnects with backoff. |
| 1013 | The instance is overloaded, or a superseding connection came within 5 seconds | Reconnects with backoff. |
| 4001 | Superseded by a newer connection | Stops. `bot.closed` resolves with the code. |
| 4401 | The token is unknown, revoked or rotated, a changed operator included | Stops. `bot.closed` resolves with the code; the operator needs a new token. |
| 4403 | The application is disabled in Cockpit | Tries again once a minute, so re-enabling brings the bot back without the operator. |

Failed authentications are limited to 30 a minute per client address, answered with HTTP 429 and `Retry-After` before any upgrade, the limit failed webhook lookups have. The hub mounts sit outside the request pipeline and have no limiter today (`http/routes.rs`), so this one is the gateway's own. A limited address is refused whatever it presents, a valid token included, until the minute is over. The same `Authorization` value from the same address inside 2 seconds counts once (*Implemented*), because Node 24's client sends a refused upgrade twice. A frame the worker does not take within 10 seconds ends the connection with no close frame (*Implemented*). A worker on the runtime's own client sees neither that status nor its `Retry-After`, so the SDK's backoff is what answers it. *Alternative:* HTTP 401 for every refusal, the previous revision, which needs a client that reads an upgrade's status: a WebSocket library, or an upgrade written over `node:https`.

Each frame is a UTF-8 JSON object in a WebSocket text message, up to 32 KiB. IDs are opaque strings. Times are UTC RFC 3339 strings assigned by the instance. Each invocation identifies the manifest version the installation is pinned to so a worker can select the corresponding handler. The following exchange shows one complete command.

*Instance → bot*, once after a successful upgrade

```json
{
  "type": "ready",
  "instanceId": "i1",
  "appId": "a7",
  "serverTime": "2026-11-26T11:59:40Z",
  "pingIntervalMs": 20000,
  "maxFrameBytes": 32768,
  "revisionGraceDays": 30,
  "revisions": { "current": "1.1.0", "pinned": ["1.0.0", "1.1.0"] },
  "features": ["messages.send"]
}
```

*Instance → bot*, when the set of revisions in use changes

```json
{ "type": "revisions.changed", "current": "1.2.0", "pinned": ["1.1.0", "1.2.0"] }
```

*Instance → bot*, when a member invokes `/rzut 2d6`

```json
{
  "type": "command.invoke",
  "interactionId": "q9",
  "installationId": "n4",
  "serverId": "s2",
  "channelId": "c8",
  "actorId": "u3",
  "manifestVersion": "1.0.0",
  "name": "rzut",
  "args": { "dice": "2d6" },
  "expiresAt": "2026-11-26T12:00:15Z",
  "ttlMs": 15000
}
```

*Bot → instance*, then *instance → bot* after the message commits

```json
{ "type": "interaction.reply", "interactionId": "q9", "text": "2d6 → 8" }
```

```json
{ "type": "interaction.result", "interactionId": "q9", "messageId": "m5" }
```

*Bot → instance*, instead of a reply, when the command cannot be answered

```json
{ "type": "interaction.decline", "interactionId": "q9", "reason": "Use a form like 2d6." }
```

```json
{ "type": "interaction.result", "interactionId": "q9", "declined": true }
```

- **Forward compatibility (*Decided*).** A bot ignores frame types and fields it does not know; the instance may add either within `stellarr.bot.v1`. The instance is strict towards the bot: unreadable envelopes and unknown frame types close the socket with 1002, oversized messages with 1009. An instance in the field is often older than the SDK a worker was built with, so that strictness needs a way to grow: `ready` carries `features`, the names of what this instance accepts beyond the frames of the first version of this document. It was empty until 2026-12-25 and has held `messages.send` since (*Messages of its own* below). A bot sends a frame or a field added later only when `ready` names it. `ttlMs` is the time left when the frame was written, for a worker whose clock differs from the instance's; `expiresAt` is authoritative on the instance.
- **Revisions (*Decided*).** `revisions.pinned` lists every manifest version at least one installation is pinned to, and `current` is the approved one. `revisions.changed` follows whenever the list changes: an approval, an acceptance, an uninstall, a limit that ran out. A worker checks its handlers against the list when it connects, instead of learning from a caller's timeout that one is missing. *Alternative:* no list, and the worker meets versions one invocation at a time.
- A reply contains 1–2,000 UTF-16 units of text that is nonblank after trimming (*Decided*; the first draft said UTF-8 bytes, which is not the measure ordinary messages use). The cap is this contract's own: an ordinary message holds up to 20,000 units, and up to 100,000 when the excess is fenced code (`messages/mod.rs`). The instance binds each interaction to the authenticated application, installation, channel and invoker. A bot-supplied destination or author is an invalid frame.
- **Decline (*Decided*).** A decline ends the interaction without a message. The caller sees a private notice at once, instead of waiting out the window or reading an error the whole channel sees. `reason` is optional, up to 200 UTF-16 units without control characters, shown only to the caller as literal text attributed to the bot. It is kept on the interaction row and nowhere else: no message, audit record or log has it, and it goes when housekeeping deletes the row. Until then C.3's route can give it to a caller who was disconnected. A bot can use a decline to tell the caller something nobody else sees. That use is accepted: v1 has no other private answer. *Alternative:* no decline frame.
- An invocation has a 15-second window starting at acceptance. Each newly accepted invocation is dispatched at most once. Offline or saturated bots fail immediately. Disconnecting does not queue or replay commands. A worker that still has the ID and computed text can reconnect and retry its reply.
- **Interaction record (*Decided*).** Accepting an invocation stores one row: installation, channel, invoker, request ID, command, expiry and state (`pending`, `answered`, `declined`, `timeout`, `invalid`). An answered row keeps the message ID and a digest of the reply text. Every row keeps a digest of its arguments, which is how a repeat of a request ID is told from a reuse of it (*Implemented*); the arguments themselves are not kept (section 4.5). Both digests are HMAC-SHA-256 under keys derived from the instance's master key, so a copy of the database alone cannot test a guess at a short argument. A declined row keeps the reason. A row accepted under slow mode keeps the post time its acceptance replaced (section 4.6). Every guarantee below reads this row, which is why they hold across reconnects and instance restarts. Housekeeping deletes rows once their receipt window has passed, and a restore deletes them all (section 3).
- **How an interaction ends (*Decided*).** A pending row leaves that state once, in one transaction, and the caller's connections get `CommandFinished` (C.3) after it commits. A reply makes it `answered` and a decline `declined`. A change to a grant makes it `invalid` in its own transaction, and a change of access does through the journal, at whichever of the reply's commit, the watcher and the timer runs first (section 4). The instance makes it `timeout` at `expiresAt`, unless the journal says it is `invalid`: one worker sleeps until the nearest expiry, and when the instance starts it first ends every row already past its expiry, so a restart loses no outcome. (Until the implementation this said a timer for each pending row. What a caller or a worker observes is the same.) A first reply that reaches a row in `timeout` gets `expired`. *Alternative:* reuse the `clientMessageId` replay of an ordinary send; it forgets the reply when a moderator deletes the message, so a retry would post it again.
- The client submits a unique request ID for each intentional invocation. Within five minutes, a still-authorized repeat by the same actor for the same installation, channel and request ID returns the original invocation status, including after instance restart. A changed command or arguments with that key conflicts. Two intentional rolls use different keys.
- The instance atomically stores the message and marks the interaction answered. While still authorized, an identical reply retry within five minutes of commit returns the same `messageId`, including after reconnect or instance restart, and also when the message has since been deleted. A different text conflicts. A first reply arriving at or after expiry fails. After the receipt window, the ID cannot produce a new message.
- A rejected reply or decline receives `{"type":"interaction.error","interactionId":"q9","code":"expired"}`. Codes are `invalid_reply` (bad text or extra fields), `unknown_interaction` (unknown ID or another app's ID), `access_revoked`, `expired`, `conflict` (a different text, or a reply after a decline) and `rate_limited`. A rate limit includes a positive `retryAfterMs`. A retry is useful only while its applicable window is open. As implemented: `rate_limited` is reserved and the instance sends none; a reply to a row that ended `invalid` gets `access_revoked`; a decline repeated for a declined row gets its result again.
- Stellarr bounds pending work and invocation rates per member and installation. Capacity exhaustion returns a retry delay to the invoking client and never enqueues work for later delivery. A handler that neither replies nor declines produces a timeout for the caller.
- **A bot that stops answering (*Decided*).** A worker can keep its connection and its pongs while its handlers answer nothing. After 5 invocations in a row that end in `timeout`, counted per application, with any reply or decline starting the count again, the instance stops dispatching to that bot. For 60 seconds every invocation of it answers 503 `bot_unavailable` at once: nothing is stored and no slow-mode time is taken. Then one invocation is dispatched as a trial. An answer resumes dispatch; another timeout doubles the pause, up to 10 minutes. A reply or a decline that arrives during the pause, for an interaction accepted before it, resumes dispatch as well (*Implemented*). The commands stay in the list throughout, and Cockpit shows the application as not answering. A timeout of an interaction left pending by a lost or superseded connection is not counted. The numbers are a starting point, as the limits below are.
- **Limits (*Decided* for now).** 5 invocations per 10 seconds per member, 64 pending interactions per installation, 256 per application. The numbers are a starting point, to be revisited once there is something to measure.

### Messages of its own

*Proposed on 2026-12-25 and implemented as written.* An instance that takes these frames lists `messages.send` in `ready.features`. One that does not would close the connection on the first of them.

*Instance → bot*, after `ready` and whenever it changes

```json
{
  "type": "destinations.changed",
  "installations": [{ "installationId": "n4", "channelIds": ["c8", "c9"] }],
  "more": false
}
```

*Bot → instance*, then *instance → bot* after the message commits

```json
{ "type": "message.send", "installationId": "n4", "channelId": "c8", "key": "push-1024", "text": "3 commits to **main**" }
```

```json
{ "type": "message.result", "installationId": "n4", "channelId": "c8", "key": "push-1024", "messageId": "m7" }
```

```json
{ "type": "message.error", "installationId": "n4", "channelId": "c8", "key": "push-1024", "code": "rate_limited", "retryAfterMs": 1800 }
```

- **Where it may post.** `destinations.changed` is how a worker learns it. The first after each `ready` is the whole list, sent also when it is empty, so the worker knows that it has all of it. A later one names only the installations that changed, each with every channel it has now; one with an empty list may no longer post anywhere. A list that does not fit one frame is cut into several, and `more` says that another follows. It is sent to every worker, a bot without the permission gets an empty one, and an SDK from before it ignores it. It follows an install, an edit of the channels, an accepted revision or operator, an approval, an uninstall, a deleted channel or server, and a revision's limit that ran out. An installation that may not post now, for whatever reason, is left out, and the reason is not given. *Alternative:* names of servers and channels as well, which every worker would then hold for every server that installed it, and which the bot's operator can ask the server owner for.
- **What is checked, and when.** One transaction looks at the rights and stores the message, on the database's single writer, so nothing is stored after a revocation commits. It asks, in this order: is the credential of this connection still the bot's and the bot enabled, and is the installation the bot's own (`unknown_installation`); may it post at all (`not_permitted`, section 3); did the server owner choose this channel for it (`channel_not_allowed`, also for a channel that is gone or never was); was the key used (below); is it within the rate. No member stands behind such a message, so no member's permissions are looked at, slow mode does not apply, and nobody's read marker moves. The list the worker was sent plays no part in it.
- **The message** is integration-authored ([webhook contract, section 2](WEBHOOK-CONTRACT.md#2-integration-authored-messages)): written by the installation's author row, labelled as a bot's, without mentions, notices, previews or GIFs. Its marker has no invoker and no command, so no line stands above it, and only `manageMessages` deletes it. `text` has the measure of a reply: 1–2,000 UTF-16 units after trimming.
- **The key** is the bot's name for the message, 1–64 visible ASCII characters. It belongs to one channel of one installation, as a webhook's `Idempotency-Key` belongs to its webhook: the same key in two channels is two messages. For 24 hours a repeat with the same text returns the first `messageId` and posts nothing, after a restart of the instance too and when the message has since been deleted. A repeat with another text gets `conflict`. A key is required, because a worker cannot tell a lost message from a lost receipt. The row holds an HMAC of the text and not the text. The window is longer than a reply's 5 minutes because there is no interaction that ends: a worker that comes back after a night may handle the evening's events again, and a key made from the event's own id keeps it from posting them twice. *Alternative:* a webhook's 5 minutes.
- **Limits.** An installation posts at most 30 messages in 60 seconds, a webhook's rate. `rate_limited` carries `retryAfterMs`, and only a stored message counts, so a refusal and a repeat cost nothing. An installation may have 100 channels to post in, so that what a worker is told of one always fits one frame.
- **Codes.** `invalid_message` (the text, the key, or a field that is not named here), `unknown_installation`, `not_permitted`, `channel_not_allowed`, `conflict` and `rate_limited`. Only `rate_limited` is worth a retry by itself. An answer repeats `installationId`, `channelId` and `key` as they were sent, or `null` for one that was not text. A fault inside the instance gives no answer: the worker asks again with the same key.
- **Not queued.** The instance holds nothing for a bot. A worker that is disconnected keeps its own messages until it is back.

## 6. Author SDK

The server-side entry point is `@stellarr/sdk/bots`. It maps typed command arguments to an author handler, submits its returned text, and resolves `close()` when the connection is closed. The transport owns reconnection and reply retries. A retry reuses the handler's computed reply. For dice, this preserves the original roll.

**Package (*Decided*).** The entry is a `./bots` export of the existing `@stellarr/sdk`. Version 0.6.0 exports only `.`, the browser client for activities, beside the `stellarr` CLI, so this adds an export and files in `sdk/package.json`.

**Transport (*Decided*).** The SDK uses the runtime's own `WebSocket` and adds no dependency to a package that has none. Measured on Node 24.17, that client sends the `Authorization` header (through `headers`, Node's addition to the browser's constructor), refuses a redirect and reports close codes. It shows neither a failed upgrade's status nor a protocol Ping, which is why section 5 puts refusals in close codes and liveness in frames. `engines` allows Node 22, and the same was measured on 22.23.5 on 2026-12-03, with one difference: after a refused upgrade Node 22 fires `error` and no `close`. Two rules follow (*Implemented*). An `error` before `open` ends the attempt. The SDK times the upgrade itself, at 10 seconds, since neither version does. *Alternative:* depend on `ws`.

```js
import { connectBot, decline } from "@stellarr/sdk/bots";
import { rollDice } from "./game.js";

const bot = await connectBot({
  instance: process.env.STELLARR_URL,
  token: process.env.STELLARR_BOT_TOKEN,
  commands: {
    rzut: ({ args }) => rollDice(args.dice) ?? decline("Use a form like 2d6.")
  }
});
```

Here `rollDice(expression)` returns display text, or nothing for an expression it cannot read. A handler may also return a promise of that text. Its context exposes the fields of `command.invoke`. A handler that returns `decline(reason)` sends `interaction.decline`. A handler that throws sends a decline with no reason and reports the error to the operator's log (*Decided*), so a bug costs the caller no 15-second wait.

**Handlers and revisions (*Decided*).** `commands` is keyed by name across every revision the worker serves, and the context carries `manifestVersion` for a handler whose arguments differ between them. An invocation that names a command with no handler is declined at once without a reason and logged, so the caller does not wait out the window. Given the manifests it serves (`manifests`, the parsed files), `connectBot` rejects before it connects when a declared command has no handler, and logs every revision in `revisions.pinned` for which it was given no manifest.

**Messages of its own (*Proposed*).** `bot.send({ installationId, channelId, text, key })` resolves with the receipt, or rejects with a `SendError` that carries the `code` of section 5 or one of the SDK's: `unsupported` (the instance does not list the feature, and nothing was sent), `timeout` and `closed`. It is a promise that ends: it waits through a lost connection and the rate limit for `timeoutMs`, two minutes by default, and sends again with the same key. The messages of one installation go out one at a time, in the order of the calls. A key that is left out is random, which covers a lost connection and not a restarted worker. `uncertain` on the error says that the message may be there although no receipt came. `installationId` may be left out when the list names the channel. `bot.destinations` is the list, and `onDestinations` is called when it changes. On an instance with the feature `connectBot` resolves once the list is there. `splitText` cuts a long text into messages, and `escapeText` keeps somebody else's text from formatting one.

**What an author meets first (*Proposed*).** `bot.state` is `connecting`, `ready`, `disabled` or `closed`, and `onState` is called at each change, before `connectBot` has resolved too, since it resolves alike for a bot that is connected, disabled or refused. `bot.features` is `ready.features`. `commands` may be left out. `stopOnSignals` closes the bot on SIGTERM and SIGINT. When a connection cannot be opened, the SDK asks the same address once with an ordinary request, without the credential, and logs what it finds: a name that does not resolve, nothing listening, a certificate, a proxy that forwards no upgrades, a redirect. The runtime's `WebSocket` tells none of these apart. `@stellarr/sdk/bots/testing` has `startTestInstance`, an instance for a bot's own tests that speaks section 5 on a loopback port.

**Giving up.** `bot.closed` resolves with the close code when the SDK stops for good (4001 or 4401, section 5), so a worker can exit with a status its supervisor does not restart.

**Starting, waiting and stopping (*Implemented*).** `connectBot` rejects only for what it can tell before any request: an address or a scheme it refuses, a token, `commands`, `manifests` or `ca` it cannot use, or a signal already aborted. Otherwise it resolves at the first `ready`, or at the list of destinations that follows it on an instance that sends one (*Proposed*). It also resolves when the first connection is closed with 4001, 4401 or 4403, so the worker always has `bot.closed` to wait on, already resolved in the first two cases. A connection it cannot open is no rejection: the SDK keeps trying. Between tries it waits from half to the whole of the smaller of 30 seconds and 500 ms doubled for each failure since the last `ready`. After 1001 it reconnects within half a second, and after 4403 once a minute. `signal` takes an `AbortSignal`: aborting it stops the bot as `close()` does, and before `connectBot` has resolved it rejects with the signal's reason.

The SDK is optional: an operator can implement section 5 directly. Porting an existing Discord bot is described in [Appendix B](#appendix-b-discord-portability).

## 7. Acceptance cases

| Exercise | Observable result |
| --- | --- |
| Admit Dice, install on server A in `#games`, invoke `/rzut 2d6` | One invocation reaches the worker and one attributed reply appears in `#games`, headed by who used `/rzut`. The worker receives only the fields in section 5. |
| Install Dice on server B as well | The same connection serves two distinct installation IDs. Removing A leaves B operational. |
| Try a non-owner install, a command in an unselected channel, or a forged destination | Management and dispatch are denied as applicable. The forged reply produces no message. |
| Remove the grant, delete the channel, or revoke the user's channel access while the handler is running | The late reply cannot commit. Restoring the grant or the access leaves the old interaction invalid. |
| Type `/status` on a server where Dice also declares `status` | Nothing runs. The list shows the client's command and Dice's, and the member picks one. |
| Leave an approved update unaccepted past the limit set in Cockpit | The installation exposes no command and is flagged for its owner. Accepting the revision restores its commands. |
| Invoke in a private channel the owner selected | The reply commits. No role or override names the bot. |
| Reply with `@ada https://example.com` | Ada gets no inbox entry, e-mail or push, and no preview card is stored. |
| Invoke `/rzut` with an expression the bot cannot read | The worker declines. The caller alone sees the reason at once. The channel gets no message. |
| Invoke twice in a slow-mode channel | The second invocation is refused with the wait, as a second message would be. |
| In a slow-mode channel, invoke with an expression the bot declines, then invoke again | The second invocation is accepted: the decline gave the time back. An ordinary message sent while the first was pending is refused with the wait. |
| Drop the socket after a reply commits but before the receipt arrives | Retrying the same computed text yields the first message ID. The channel history contains one roll. |
| Delete the reply as a moderator, then retry the same reply | The retry yields the first message ID. Nothing is posted again. |
| Repeat an invocation with the same request ID, restarting the instance in between | The original status is returned. The worker sees one `command.invoke`. |
| Start a second worker with the same credential | It becomes the active connection. The first is closed with 4001, its SDK does not reconnect and `bot.closed` resolves with 4001. A third started within 5 seconds is closed with 1013 and retries. Interactions the first left pending are not sent again. |
| Open the gateway without a credential, with a member's session cookie, with a revoked token, or through the bundled Nginx with a valid one | 401, 401, an upgrade closed with 4401 before any `ready`, and a working connection that survives two minutes idle on its pings and pongs. |
| Fail the authentication 31 times in a minute from one address | 429 with `Retry-After`, before any upgrade. |
| Stop answering pings while the socket stays open | The instance closes with 1001 after 45 seconds. |
| Restart the instance with a worker connected | The worker's socket closes with 1012 and the SDK reconnects. |
| Give the SDK a `ws://` address without `allowPlaintext`, then with it for a public host name, then with it for a container's name | Rejected before any request, twice; then a working connection. |
| Give another member a role while a command is pending, then change a role the invoker holds | The first leaves the interaction pending. The second makes it `invalid`, and the caller is not told of a timeout. |
| Send a frame of an unknown type, then one over 32 KiB | 1002, then 1009. |
| Approve an update that adds an argument | Server A, which has not accepted it, keeps working with `manifestVersion` 1.0.0. Server B accepts and gets 1.1.0. Both are served over one connection. |
| Approve an update that only changes a description | Every installation shows it at once and stays installed. |
| Delete the last selected channel | The installation remains, exposes no command and is flagged for the owner. |
| Change the recorded operator in Cockpit while a handler is running, with Dice on servers A and B | The connection closes with 4401, and reconnecting with the old token is closed with 4401 again. Both installations expose no command and the late reply cannot commit. A worker that connects with the new credential receives nothing yet. A's owner accepts the new operator and gets the commands back. B stays suspended and the worker receives nothing from it. |
| Disable Dice in Cockpit while a handler is running | The connection closes with 4403 and the late reply cannot commit. The worker tries again once a minute and connects by itself after re-enabling. The old interaction stays invalid. |
| Stop the worker and open the command list in `#games` | For 30 seconds Dice's commands are listed and an invocation answers 503 to the caller alone. After that they are absent. They return when the worker reconnects, without a reload. |
| Restart the worker inside 30 seconds | No client receives `ChannelCommandsChanged`, and the commands are listed throughout. |
| Let five invocations in a row time out with the worker connected | The sixth answers 503 at once and the worker receives nothing. After 60 seconds one invocation is dispatched; its reply resumes dispatch. |
| Exceed the invocation rate | The caller gets a retry delay. The worker receives nothing for the refused invocations. |
| Hold 64 pending interactions on one installation and invoke again | 429 with `Retry-After`. The worker receives nothing for it. |
| Restart the instance with an interaction pending, and do not reply | After the expiry the caller's `GET /api/interactions/{id}` says `timeout`. A reply sent then gets `expired`. |
| Reply with another text after the reply commits; reply after a decline | `conflict` both times. One message, or none. |
| Repeat a request ID with other arguments | 409. The worker sees one `command.invoke`. |
| Reply `@wszyscy` to a command invoked by a member who holds `mentionEveryone` | Nobody gets an inbox entry, e-mail or push, and the word is plain text. |
| Reply with nothing but the page link of a GIF (GIPHY's, or the instance's custom GIF provider's) | The reply shows the link. No client contacts GIPHY for it, and the instance does not ask its provider. |
| Disable the invoker's account while the handler is running | The late reply cannot commit. |
| Read `actorId` for one member on servers A and B, and again after reinstalling on A | Three different values, none of them the account ID. |
| Approve an update that removes an option, with server A not accepting | A still sends the option under `manifestVersion` 1.0.0. |
| Connect a worker that has no handler for a declared command, then invoke it | The caller sees a decline at once. With `manifests` given, `connectBot` rejects before it connects. |
| Delete the reply as its invoker, then try as another member without `manageMessages` | Deleted; refused. |
| Submit a manifest with a duplicate key, with an unknown field, with an approved version under another digest, with a lower version, and with a name of 65 bytes | Each is refused naming the fault, and `stellarr bot validate` says the same of each. |
| Install, or accept a revision, without a fresh second step under a policy that asks for one | Refused with `fresh-mfa-required`. |
| Admit, install, accept a revision and uninstall, then read the audits | The Cockpit action is a line with the action `operator` on the instance's own server; the others are lines of server A with the acting member. None holds an argument or a credential. |
| Transfer server A, then delete it | The new owner manages the installation. Deleting the server removes its installation, channel grants and interactions, and the worker receives nothing from it. |
| Restore a backup taken before the credential was rotated | The token of the backup and the newer one are both closed with 4401. A credential generated after the restore connects. No interaction row is left. |

For messages of a bot's own (*Proposed*):

| Exercise | Observable result |
| --- | --- |
| Install a reporter that only posts, with `#news` chosen, and send | The worker is told `#news` and nothing else. One message appears there under the bot's name with the `bot` label and no line above it. |
| Send to a channel that was not chosen, to one of another server, to one that does not exist | `channel_not_allowed` each time. Nothing is posted, and the three cannot be told apart. |
| Send for an installation of another bot | `unknown_installation`. |
| Send from a bot that has only `commands.respond`, or on a revision that has no `messages.send` while a newer one has | `not_permitted`. The owner accepts the newer revision: the worker is still told no channel until the owner chooses one. |
| Approve a revision that withdraws `messages.send` | `not_permitted` at once on every installation, those pinned to an older revision included. |
| Deselect or delete the channel, change the operator, disable the bot, uninstall, then send | Nothing is posted. The worker is told the new list, or its connection is closed. |
| Send the same key and text twice, with a restart of the instance in between, and after the message was deleted | The first `messageId` each time, and one message. With another text: `conflict`. In another channel: a second message. |
| Send 31 messages in a minute | The last gets `rate_limited` with the wait, and the SDK sends it when the wait is over. |
| Send `@everyone https://example.com` | Nobody is notified, and no preview is stored. |
| Connect an SDK from before 2026-12-25 to a newer instance | It ignores `destinations.changed`, and its commands work as before. |
| Connect a newer SDK to an instance from before 2026-12-25 | The SDK sends no frame the instance does not know. `bot.send` rejects with `unsupported`, and commands work. |
| Restore a backup, then give the bot a new credential | The channels are as the copy has them, and a key from before the restore posts again. |

Further contracts can add passive events, moderation, private responses and voice/music, as messages of its own were added here. Each needs an explicit capability, its own data disclosure and revocation rules. The two grants above authorize none of those operations.

## 8. Channel webhooks

Moved to the [incoming webhook contract](WEBHOOK-CONTRACT.md). It is the first use case and has no dependency on this document; this document depends on its section 2.

**Order (*Decided*).** Bot commands ship with incoming webhooks or after them, never before. The author row, the message marker, the migration of the post-time trigger and the client floors are that contract's, and its section 2 was confirmed with this document on 2026-12-03. The line that names the invoker (section 4.5) is drawn only by a client that knows the marker, so the floor raised for the label covers it too.

## 9. Changes from the first draft

| Change | Section | Reason |
| --- | --- | --- |
| Bot identity is an author row, and the bot holds no permissions | 1, 3, 4.2, [webhook 2](WEBHOOK-CONTRACT.md#2-integration-authored-messages) | `Messages.AuthorId` is a `RESTRICT` foreign key to `Users`, and `permissions::authorization` gives nothing to anybody who is not an enabled member. A member-like identity would appear in member lists, mentions, roles, moderation and ownership. |
| Gateway at `/hubs/bots`, no `Origin`, stated ping timing | 5 | `infra/nginx.conf` forwards upgrades only under `/hubs/`; `realtime/origin.rs` requires an `Origin`. |
| Reply shows who invoked which command | 4.5 | The bot cannot name the actor and audit omits arguments, so replies were anonymous. |
| `interaction.decline` | 5, 6 | A bad argument otherwise costs a public error message or a 15-second timeout. |
| Mention, preview and formatting rules live on the message | 4.4, [webhook 2](WEBHOOK-CONTRACT.md#2-integration-authored-messages) | Server and client derive mentions, links and previews from the text alone today. |
| One persisted interaction row; access re-checked at reply commit | 4, 5 | Restart-proof receipts need stored state regardless. Eager invalidation on role and override changes was left *Open* then and is *Decided* now. |
| Installations pinned to the accepted revision | 3, 5 | Suspending on every schema change is an outage per update and made `manifestVersion` redundant. |
| `author` in the manifest, operator recorded in Cockpit | 2 | A self-hosted bot's operator is the instance owner, not the author. |
| A newer connection supersedes the older | 5 | A half-open socket would lock out a restarted worker; 409 was not specified as retryable. |
| Invocations count for slow mode | 4.6 | Slow mode is per author. |
| Unknown frames and fields ignored by the bot; `ttlMs`, `serverTime` | 5 | Additive evolution inside v1; clock skew. |
| Reply length in UTF-16 units | 5 | The measure ordinary messages use. |
| Second step, audit tables, cascade triggers, backups, empty selection | 3 | Unspecified in the first draft. |
| GitHub discovery and Discord portability moved to appendices | A, B | Neither is needed to ship v1 commands. |
| Webhooks moved to their own document | 8 | Independent, and proposed to ship first. |
| New *Open* items: localization, who may manage, shown arguments, limits, client surface | 2, 3, 4, 5 | Decisions the first draft did not name. |

### Checked against `main` at `c120fcaa` (2026-11-27)

The revision above was written against a checkout from before `6b6f4f53`. These statements changed since, or were wrong then:

| Change | Section | What landed |
| --- | --- | --- |
| The client has a command list; names can match its built-in commands | 4.1, 4 *Client surface* | `835110bd` added the composer's command registry. |
| Three language packs, English as the fallback | 2 | `f402225b`, `1923e3a8`. |
| New tables and triggers are a `MIGRATIONS` entry | 3 | `c361fecf` versions the schema with `user_version`. |
| Member posts pass through `PostQueue` | 4 *Revocation* | `de169594` batches waiting posts in one transaction. |
| Cockpit's second step matches activities | 3 | Installing an activity asked for a fresh second step all along; the earlier text said it did not. |
| Reply cap named as this contract's own | 5 | Ordinary messages allow 20,000 units. |
| Link to the activity contract; manifest bounds; SDK package | intro, 2, 6 | The contract is `sdk/CONTRACT.md`, now at 0.3.0 with most of it implemented. |

### Decisions of 2026-11-27

| Question | Section | Decision |
| --- | --- | --- |
| Who may manage installations | 3 | The server owner only. |
| How a reply is stored | 4 | A write of its own, outside `PostQueue`. |
| Localization of the manifest | 2 | One name and one description; the author picks the language. |
| Manifest bounds | 2 | This contract's own: 32, 80 and 240. The 80 became 64 on 2026-12-03. |
| Life of a superseded revision | 3 | A number of days set in Cockpit, 30 by default. |
| Arguments beside the reply | 4.5 | Not shown and not stored. |
| Membership, role and override changes | 4 | Invalidate pending interactions at once. The mechanism was Proposed then and confirmed on 2026-12-03. |
| Client surface | Appendix C | A first proposal, Proposed then apart from the three rows at the end of this table, and confirmed on 2026-12-03. |
| Names shared with built-in commands | 4 | Always a selection from the list. |
| Limits | 5 | The suggested numbers, for now. |
| SDK package | 6 | A `./bots` export of `@stellarr/sdk`. |
| A changed operator | 3 | Suspends every installation at once until its owner accepts, and rotates the credential. What counts as a change was Proposed then and confirmed on 2026-12-03. |
| Commands of an offline bot | C.1 | Hidden from the command list. |
| Typing a `boolean` | C.5 | `true` or `false`, in every language. |
| The pending line after a reload | C.4 | Gone; it lives in the invoking tab only. |

### Checked against `main` at `d53ac430` (2026-12-02)

128 commits landed after `c120fcaa`. These statements changed since, or were wrong then:

| Change | Section | What landed, or what the code says |
| --- | --- | --- |
| A reply calls on no whole channel | 4.4, [webhook 2](WEBHOOK-CONTRACT.md#2-integration-authored-messages) | `1bfdc793` stamps `Messages.GroupMention` from what the author holds (`messages/post.rs`), and notices follow the stamp. |
| A reply that is a GIPHY link stays a link | 4.4, [webhook 2](WEBHOOK-CONTRACT.md#2-integration-authored-messages) | The client turns a text that is only a GIPHY page link into a GIF by itself (`lib/messages/parts.ts`). |
| The access journal is the mechanism, and the account's state is among the checks | 4 *Mechanism*, 4.2 | `8c6c6008` journals access changes in `RealtimeChanges` and wakes a watcher on each commit. `permissions/snapshot.rs` leaves a disabled account out; the scheduled sender (`8cf45086`) also reads `SecurityRecoveryRequired`. |
| Cockpit actions go to the instance's own server audit | 3 | Only the CLI writes `OperatorAuditEntries`. The panel records through `panel::record`. |
| Twelve built-in commands | 4 *Client surface* | `35cf79ed`, `ec42f4d9` and `202aad24` added schedule, poll and event. |
| The package is at 0.6.0 | 6 | Still one export and no dependency. |
| The author's URL follows the activity manifest's rule | 2 | `8d1fe0e1` gave activities an `author` with a checked URL. |
| A reply's storage has a precedent | 10 | `10208cdc` made `post::post` a shared entry; server events call it in their own transaction. |

### Changes of 2026-12-02

| Change | Section | Reason |
| --- | --- | --- |
| A decline, timeout or invalidation gives the slow-mode time back | 4.6 | Slow mode reaches six hours; a misspelt argument cost that. |
| Refusals in close codes; liveness in frames; a table of close codes | 5 | A client on the browser's interface shows neither an upgrade's status nor a protocol Ping. |
| Disabled closes with 4403 and is retried | 3, 5 | Re-enabling otherwise needed the operator to restart the worker. |
| Options are pinned without exception | 3 | A removed option gave a pinned installation arguments no revision describes. |
| `revisions` in `ready`, `revisions.changed`, the order of release | 3, 5, 6 | The worker was required to serve versions nothing told it about. |
| A decline's reason is kept on the interaction row | 5, C.3 | Section 5 said it was never stored and C.3 returned it. |
| The actor ID has a derivation | 4.3 | Every ID on the instance is an account's own; "opaque" needed a rule. |
| A failed-authentication limit; the gateway as a mount of its own | 5 | The hub mounts have no limiter and fix their subprotocol. |
| `timeout` is a state of the row | 5, C.3 | C.3 named an outcome the row could not hold, and a restart lost it. |

### Decisions of 2026-12-02

| Question | Section | Decision |
| --- | --- | --- |
| Commands of a bot that just went offline | C.1 | Listed for 30 seconds more, answering 503; the event waits as long. |
| A bot that is connected and answers nothing | 5 | Dispatch stops after 5 timeouts in a row, with a trial after a pause. |
| What supersession leaves | 5 | Pending interactions stay pending; a superseding connection within 5 seconds is closed with 1013; the SDK reports 4001. |
| Credentials after a restore | 3 | All revoked; the instance owner generates new ones. |
| How an interaction ends | 4 *Mechanism*, 5, C.3, C.4 | Five states with `timeout` among them, set by a timer that a restart rebuilds and that reads the journal first; a neutral notice for `invalid`. |
| The reply in the client | 4.7, C.6 | Ordinary actions; the invoker may delete it; a card of the bot; no bot command in a thread's composer. |
| Text in arguments and manifests | 2, C.5 | Trimmed, no control characters, isolated for direction where drawn; one field per option. |
| How the manifest format grows | 2 | A new field is a new `protocol`; versions only rise; `stellarr bot validate` and a parity fixture. |
| Order of shipping | 8 | With incoming webhooks or after them. |

### Review of 2026-12-03

| Change or decision | Section | Reason |
| --- | --- | --- |
| *Decided:* `ws://` behind `allowPlaintext` for loopback, private and one-label hosts; `ca` for a private certificate | 5 | A sibling container and a self-signed instance had no way in. |
| The journal's kinds are named in full, `role` and `base-role` among them; a row about another member does not count | 4 *Mechanism* | The first wording left out the rows a role's change writes. |
| `features` in `ready` | 5 | An older instance closes on a frame it does not know, and an SDK is often newer than the instance. |
| A random wait before the command list is read again | C.1 | One event reaches every member of a server. |
| The bot's card opens from the command list | C.6 | A member saw the operator only after a reply existed. |
| A decline as a private answer is accepted | 5 | It is the one thing only the caller sees, and bots will use it so. |

### Decisions of 2026-12-03

Every statement that was still marked Proposed was confirmed as written, and one bound changed.

| Question | Section | Decision |
| --- | --- | --- |
| Author in the manifest, operator recorded in Cockpit; import of a file | 2 | Confirmed. |
| Names of bots and authors | 2 | 64 UTF-8 bytes, down from 80, so an author row's name is no longer than an account's. Webhook names follow. |
| Pinned revisions, `revisionGraceDays`, options pinned without exception, the order of release | 3 | Confirmed. |
| What counts as a changed operator; empty channel selection; second step | 3 | Confirmed. |
| The bot holds no permissions; the actor ID; invoker attribution; slow mode with the time given back | 4.2, 4.3, 4.5, 4.6 | Confirmed. |
| Authorization checked at acceptance and at the reply's commit; the journal as the mechanism | 4 *Revocation*, 4 *Mechanism* | Confirmed. `Sections` gets no trigger: the code shows it cannot change a channel's access by itself. |
| `/hubs/bots`, no `Origin`, liveness in frames, supersession, refusals and close codes | 5 | Confirmed. |
| Forward compatibility with `features`; `revisions` and `revisions.changed`; reply length; decline; the interaction record | 5 | Confirmed. |
| Transport on the runtime's own `WebSocket`; a thrown handler declines; handlers and revisions | 6 | Confirmed. The transport was still to be measured on Node 22 then, and was the same day (section 6). |
| Client surface | Appendix C | Confirmed. |
| The integration-authored message | [webhook 2](WEBHOOK-CONTRACT.md#2-integration-authored-messages) | Confirmed there on the same day. |

The numbers in these tables are starting points, as the limits of section 5 are. Nothing in this document is *Open* or awaits confirmation after these.

### As built (2026-12-03)

The implementation followed the decisions above. Where this document was wrong, or said nothing and the code had to choose, the text now says what was built and marks it *Implemented*. None of these rows was put to a review.

| Change | Section | What was built |
| --- | --- | --- |
| The bots pane is under *Integrations* | 1 | *Server settings → Integrations → Bots*, beside the webhooks. |
| `permissions` holds `commands.respond`, once | 2 | The manifest rule, the same on the instance and in `stellarr bot validate`. |
| Identical bytes are idempotent for the current revision only | 2 | The bytes of an older revision are a version that is not higher. |
| The grace setting has a range | 3 | 1 to 365 days. |
| A decline's commit reads the journal | 4 *Mechanism* | A fourth place beside the reply's commit, the watcher and the expiry. |
| Plain HTTP for the gateway through the bundled Nginx | 5 | Exactly `/hubs/bots`, from a private peer that is no listed proxy. The sibling container of section 1 could not connect before it. |
| What a well-formed bearer is; 400 without the subprotocol | 5 | One header, one space, a token of 1 to 256 visible ASCII characters. |
| Close codes 1007 and 1011; a binary message closes with 1002 | 5 | 1007 is the WebSocket crate's own code for text that is not UTF-8. No test of the gateway covers it yet. |
| A doubled refused upgrade counts once; a write waits 10 seconds | 5 | Node 24 sends a refused upgrade twice. |
| One worker ends expired rows | 5 | No timer for each row. |
| Keyed digests of the arguments and of the reply | 5 | An unkeyed digest of a short argument could be reversed from a copy of the database, against section 4.5. |
| `rate_limited` as an `interaction.error` is reserved | 5 | Nothing sends it. |
| An answer during the pause resumes dispatch | 5 | Any reply or decline ends the pause. |
| Node 22 measured; two transport rules | 6 | An `error` before `open` ends the attempt; the SDK times the upgrade. |
| When `connectBot` resolves and rejects, the waits between tries, `signal` | 6 | Section 6, *Starting, waiting and stopping*. |
| `authorId` in a listed command; the card's route | C.1, C.6 | The card opens from the command list by the author row's id. |
| Problem codes of an invocation; 202 and 200 for a repeat | C.2 | Section C.2. |
| `pending` and explicit nulls in an outcome | C.3 | Section C.3. |
| The management routes and their 409 codes | Appendix D | Sections 2 and 3 gave their effects and no addresses. |
| The bot migration has no number | 10 | `MIGRATIONS` takes one entry for each added column beside the entry with the tables, and the webhook entries come first. |

### Proposed on 2026-12-25

A bot that reports what happens somewhere else needs to post without being asked, which section 7 had left to a further contract. Each row is implemented as written and awaits the owner's confirmation.

| Question | Section | Proposal | Alternative |
| --- | --- | --- | --- |
| How a bot is allowed to post | 2 | A permission of its own, `messages.send`, inside `protocol` 1. | A new `protocol`. |
| Where it may post | 2 | Channels chosen for that alone, none to begin with. | The channels its commands work in. |
| What it learns | 2, 5 | Identifiers of its installations and of their chosen channels. | Names as well. |
| A permission that is withdrawn, or not yet accepted | 3 | Both the accepted and the current revision must have it. Moving to a revision without it forgets the channels. | The accepted revision alone, for as long as it is supported. |
| Editing the channels | 3 | No second step. | A second step when a channel is added, as for a new webhook. |
| Audit | 3 | The grant and its channels, not each message. | A line for each message. |
| After a restore | 3 | The channels stay, the keys go. | The channels go too. |
| Repeats | 5 | A key per channel, required, for 24 hours. | 5 minutes, as for a webhook. |
| Rate | 5 | 30 messages in 60 seconds for an installation; 100 channels at most. | A rate for each channel. |
| Slow mode | 5 | Does not apply, as for a webhook. | |
| In the SDK | 6 | `bot.send` ends within `timeoutMs`; `state`, `features`, `splitText`, `escapeText`, `stopOnSignals`, the cause of a failed connection, `@stellarr/sdk/bots/testing`. | |

## 10. Where this meets the current code

*This table describes `main` at `d53ac430`, before the implementation, and is kept as the record of what had to be built. Its "Today" column is no longer today's code.*

| Area | Today | Needed |
| --- | --- | --- |
| Gateway | One hub at `/hubs/app` (`realtime/mod.rs`). Its crate fixes the subprotocol `stellarr.v1`, admits by session cookie and `Origin`, and closes with 1001, 1012, 1013 and 4401 | A mount at `/hubs/bots` with its own subprotocol, bearer admission, the close codes of section 5 and a limiter for failed authentications. |
| Credential | No route reads an incoming `Authorization`. Secrets are `tokens::random(32)` kept as a SHA-256 digest (`auth/tokens.rs`) | The same generator and digest for the bot token. |
| Storing a reply | `post::post` (`messages/post.rs`) admits the author, stamps group mentions from what the author holds, writes inbox entries, and `post::announce` queues previews. `server_events/routes.rs` calls it inside a transaction of its own | A variant in which the author row is not the one whose permissions are checked: it admits on the invoker, stores `GroupMention` 0, and skips the inbox, previews and read marker. |
| Access changes | `RealtimeChanges` journals them by trigger, and `realtime/watcher.rs` wakes on each committed row to close connections and tell clients | The interaction records the journal's sequence number; the reply's commit, the watcher and the timer read it (section 4). A trigger for `Users.SecurityRecoveryRequired`, in the `MIGRATIONS` entry that adds the tables. |
| Slow mode | `Messages_PostTime_AfterInsert` writes the author's time for every non-system message | The acceptance writes the invoker's time and an end without a message restores it; the trigger skips marked messages ([webhook 11](WEBHOOK-CONTRACT.md#11-where-this-meets-the-current-code)). |
| Deleting a message | The author, or `manageMessages` (`messages/edit.rs`) | The invoker recorded in the marker as a third case. |
| Restore | `auth/restore.rs` ends sessions and pending sign-ins | It also clears bot verifiers and deletes interaction rows. |
| Command list | Twelve built-in commands in three groups, argument kinds `text` and `person`, none sent to the server | The fourth group and the kinds of C.5. |
| Rendering | Mentions and the GIF part come from the text; group mentions from the stamp | Driven by the marker ([webhook 11](WEBHOOK-CONTRACT.md#11-where-this-meets-the-current-code)). |
| Package | `@stellarr/sdk` 0.6.0, one export, no dependency; `stellarr validate` for activities | The `./bots` export, `stellarr bot validate` and the parity fixture. |
| Reverse-proxy guide | Names `/hubs/app` only; its samples forward the whole host, upgrades included | Name `/hubs/bots`, and say that `Authorization` has to reach the instance. |

## Appendix A. Publishing bots in StellarrActivities (deferred)

*Deferred from v1. Text carried over from the first draft, with `operator` read as in section 2.*

The proposed home for Stellarr's own bots is `Arkazzae/StellarrActivities`. Each bot lives under `bots/<id>/` with its manifest, worker source and operator instructions. A release for Dice uses the tag `bots/dice/v1.0.0` and attaches `stellarr.bot.json`. The manifest ID and version must match the tag. Third-party authors can use the same convention in their own repositories.

In *Cockpit → Bots*, the instance owner can paste a GitHub repository URL to discover the newest stable bot release per ID, or import a manifest file directly. Repository discovery considers published, non-prerelease tags matching `bots/<id>/v<semver>` with the manifest attached. Cockpit records the repository, tag and digest for review. An update from a repository must match the catalog entry's recorded source and ID. Publication alone grants no access. The bot operator deploys and pairs the worker separately.

Activity releases keep their existing `<activity-id>/v<version>` tags, ZIPs and `stellarr-release.json` index. A bot release carries no activity index. This lets the same repository URL serve both Cockpit sections, each showing only its own release type.

Acceptance case, when this ships:

| Exercise | Observable result |
| --- | --- |
| Discover a repository containing `synctube/v1.0.0` (activity) and `bots/dice/v1.0.0` (bot) | *Cockpit → Bots* offers Dice and *Cockpit → Activities* offers SyncTube. Discovery neither grants access nor starts a worker. |

## Appendix B. Discord portability

*Text carried over from the first draft.*

The same `rollDice` function can be called by a Discord command handler, which reads its own interaction options and replies via Discord. Each adapter registers its commands, authenticates and delivers replies on its own platform. The operator explicitly enables each connection and keeps the two credentials separate.

| Bot the owner has | v1 integration |
| --- | --- |
| Native Stellarr bot | Its operator supplies the manifest and connects a worker implementing this protocol. The SDK is optional. |
| Discord bot with a cooperating author or self-hostable source | Its author maps supported Discord slash commands and arguments to a Stellarr manifest and calls the shared handlers through the Stellarr adapter. Discord-specific role, member and channel objects require porting. |
| Third-party Discord bot available only through an invite link | The provider must offer a Stellarr integration before it can appear as a working bot in this catalog. A Discord install link grants access in Discord. |

Discord defines its own installation contexts, interaction delivery and Gateway. Binary compatibility with Discord clients and message relay between platforms would be separate projects. [Discord application installs](https://docs.discord.com/developers/resources/application#install-links) · [Interactions](https://docs.discord.com/developers/interactions/overview) · [Gateway](https://docs.discord.com/developers/events/gateway)

Acceptance case:

| Exercise | Observable result |
| --- | --- |
| Run a dual-platform dice bot | One Stellarr invocation produces one Stellarr reply. A Discord invocation produces one Discord reply. Credentials and channel IDs stay on their respective connections. |

## Appendix C. Client surface

*Confirmed on 2026-12-03.* This appendix covers what the web client and the instance say to each other about bot commands. None of it reaches a bot: sections 4 and 5 remain the contract for that.

It follows what the client does today. A post is an HTTP request (`POST /api/channels/{channelId}/messages`), news arrives as an event on `/hubs/app` (`MessageCreated`), and a refusal is a problem document.

### C.1 Listing a channel's commands

`GET /api/channels/{channelId}/commands` answers with the commands the caller may invoke there now.

```json
{
  "commands": [
    {
      "installationId": "n4",
      "bot": { "name": "Dice", "slug": "dice", "authorId": "w6" },
      "name": "rzut",
      "description": "Roll dice, for example 2d6.",
      "options": [
        { "name": "dice", "description": "Dice expression", "type": "string", "required": true }
      ]
    }
  ]
}
```

- A command is listed only when every check of section 4.2 passes for the caller. A channel the caller cannot see answers 404, as its other routes do.
- `bot.authorId` is the id of the installation's author row (*Implemented*). The card of C.6 is read by it, so it opens from the list before any reply exists.
- The commands are those of the revision the installation is pinned to. An installation past its limit, waiting for its owner to accept a changed operator, or with no selected channel, contributes none.
- **A bot that is offline contributes no command (*Decided*).** Its commands are hidden, not shown as blocked, the way the registry hides a built-in command the place does not have (`{ shown: false }`). The catalog a server owner installs from still shows the bot with its offline status (section 3). The client sends a slash word that finds nothing as typed, so `/rzut 2d6` entered while Dice is offline is posted to the channel as text.
- **Offline starts 30 seconds after the connection closes (*Decided* on 2026-12-02).** Until then the commands stay listed and an invocation answers 503 `bot_unavailable` (C.2). A restart or a deploy of the worker therefore does not turn a command typed at that moment into a message the channel reads. A bot the instance has stopped dispatching to because it answers nothing (section 5) stays listed as well.
- The client reads the list when it opens a text channel, and again on `ChannelCommandsChanged`. The instance sends that event, carrying `{ "serverId": "s2" }` and nothing else, to a server where the set may have changed: after an install, an edit of channels, an accepted revision, a changed or accepted operator, an uninstall, a disable or enable in Cockpit, when a revision's limit runs out, when a bot has been offline for the 30 seconds above, and when it returns after that. A connection that closes and opens again inside the 30 seconds sends nothing, so a worker restarting in a loop does not make every client on its servers read the list again. A client waits a random time of up to 5 seconds before it reads again, so a server's members do not all ask at once.
- The client also reads the list again on `PermissionsChanged` and `ChannelAccessChanged`, which it already gets when its own access changes.

### C.2 Invoking a command

`POST /api/channels/{channelId}/commands`

```json
{ "installationId": "n4", "name": "rzut", "args": { "dice": "2d6" }, "requestId": "r1" }
```

An accepted invocation answers 202.

```json
{ "interactionId": "q9", "state": "pending", "expiresAt": "2026-11-26T12:00:15Z", "messageId": null }
```

A repeat with the same `requestId` answers with the interaction's current state (section 5), which by then may be `answered` with its `messageId`. The repeat answers 202 while the interaction is pending and 200 once it has ended (*Implemented*). `requestId` is 1 to 64 visible ASCII characters.

The codes below are the `code` of the problem document (*Implemented*; the statuses were decided).

| Refusal | Answer |
| --- | --- |
| Unknown channel, installation or command, or one the caller may not use | 404 |
| A missing required value, an unexpected argument or a wrong type | 400 naming the option as `args.<option>`; a `requestId` out of its bounds is 400 naming `requestId` |
| The same `requestId` with another command or other arguments | 409 with the code `request_reused` |
| Slow mode | 429, the answer a message gets, with the code `slow_mode` and `Retry-After` |
| The invocation rate, the pending limit or a saturated bot | 429 with `Retry-After` and the code `rate_limited`, `pending_limit` (64 on the installation) or `bot_saturated` (256 on the application) |
| The bot is offline, inside the 30 seconds of C.1 or after them, or the instance has stopped dispatching to it (section 5) | 503 with the code `bot_unavailable`. Nothing is stored, no slow-mode time is taken, and the command stays in the composer. |

*Alternative:* a hub method, `InvokeCommand`. The hub's methods today are joins and notices (`JoinChannel`, `SendTyping`). A request that stores a row fits the HTTP pipeline, which already has the rate limits, the JSON body rules and the problem documents.

### C.3 Outcome

The instance sends `CommandFinished` to the caller's own connections and to nobody else.

```json
{ "interactionId": "q9", "channelId": "c8", "outcome": "answered", "messageId": "m5", "reason": null }
```

- `outcome` is the state the row ended in (section 5): `answered`, `declined`, `timeout` or `invalid`. `invalid` means that access or a grant changed on the server while the command was pending, not necessarily the caller's own (section 4). A decline carries the bot's optional `reason`, read from the row.
- The reply itself arrives as an ordinary `MessageCreated` for everyone who sees the channel. Its integration marker names the invoker and the command.
- A client that was disconnected reads `GET /api/interactions/{interactionId}`, which answers with the same body for as long as the interaction's row exists. Only the invoker may read it; anybody else gets 404. The route parameter is an id, to be listed as open in `http/secret_path.rs`.
- Both bodies carry every field, with `null` where there is nothing (*Implemented*). The route answers for a pending interaction too, with `"outcome": "pending"`; the event is sent only at an end.

### C.4 What the caller sees

- From acceptance to outcome the invoking client shows a pending line in the channel: the command as typed, and the bot's name. The line is local to that client. It is never stored, and nobody else sees it.
- **The line does not survive a reload (*Decided*).** It lives in the memory of the tab that invoked, with the interaction's ID. A reply still arrives as a message. A decline, a timeout or a revocation that lands after a reload inside the 15-second window goes unseen, and the command is not put back in the composer. Keeping the ID in the browser's storage and reading C.3's route after a reload can be added later without a change on the instance.
- `answered` removes the line. The reply stands in the history in its place.
- `declined` turns it into a private notice with the bot's reason as literal text, attributed to the bot. The notice can be dismissed and is gone after a reload.
- `timeout` and `invalid` turn it into a private notice in the instance's words and put the command back in the composer. Another try is a new `requestId`.
- **The notice for `invalid` is neutral (*Decided*).** It says that the server's settings changed while the command was running and that it can be sent again. It does not say the caller lost access, which the instance does not know to be the cause.

### C.5 The registry

- Bot commands form a fourth group after `add`, `message` and `server`. It is drawn only where the list of C.1 has entries, which is a channel's composer. A conversation between people has none.
- An entry's name and summary are the manifest's literal text, where a built-in command has message keys. It has no English alias. Its line shows the bot's name and slug.
- Options become chips: `string` uses the existing `text` kind, and `integer` and `boolean` are two new kinds. `person` is not used, since v1 has no option that names a member.
- **A `boolean` is typed as `true` or `false` (*Decided*),** in every language of the client. The chip offers the two words. Anything else is not a value, and the client says so before it sends.
- **One field per option (*Decided*).** The options are fields in the manifest's order, and Tab moves between them as it does for a built-in command (`CommandArgs.tsx`). A value may therefore hold spaces, and nothing is split out of a typed line. The client trims a `string` and refuses a control character before it sends, as the instance does (section 2).
- A typed name is matched as built-in names are, without case and without diacritics. A typed name that matches more than one command runs nothing by itself (section 4). A space typed after a whole name takes the command up, as it does for a built-in one, when the name matches exactly one command that has options.
- On a phone the group is rows in the sheet.

### C.6 The reply in the client

*Decided on 2026-12-02.*

- The reply has the actions of any message that is not the reader's own: reply, thread and reactions under the reader's permissions, pin and delete with `manageMessages`. Nobody is offered edit.
- The invoker is offered delete as well. The marker names them, and the instance admits the delete (section 4.7).
- The author's name opens a card of the bot: its name, the `bot` label, its slug and its operator. It is not an account's profile. The author row is found by nobody ([webhook contract, section 2](WEBHOOK-CONTRACT.md#2-integration-authored-messages)), and no avatar or roster entry exists for it. The same card opens from the bot's line in the command list, so a member can see who receives the arguments before sending any. The card is read from `GET /api/integrations/{id}` with the author row's id (*Implemented*), by a member of the server the row belongs to; anybody else gets 404. It answers `{ "id", "kind", "name", "slug", "operator": { "name", "url" }, "active" }`, where `kind` is `bot` or `webhook`, and `slug` and `operator` are `null` for a webhook.
- A thread's composer offers no bot command in v1. A reply always lands in the channel, with no `replyTo`.

## Appendix D. Management routes

*Implemented, 2026-12-03.* Sections 2 and 3 say what the owners can do and what follows. This appendix gives the addresses, which no review fixed. Like Appendix C, none of it reaches a bot.

### D.1 Cockpit

For the instance owner. Every route but the first two asks for a fresh second step (section 3), enabling and approving a revision included.

| Route | Does | Answer |
| --- | --- | --- |
| `GET /api/cockpit/bots` | Lists the catalog: each bot with its author, its operator, its current version, permissions and commands, whether it is enabled, paired, online and answering (section 5), and how many installations it has. | 200 |
| `POST /api/cockpit/bots/review` | Reads a manifest and says what it holds and whether the catalog has its `id`. Stores nothing. | 200 |
| `POST /api/cockpit/bots` | Admits a manifest with the recorded operator and shows the credential once. | 201 with the token. The same bytes again: 200 with no token. |
| `POST /api/cockpit/bots/{id}/revisions` | Approves an update, and says how many installations moved to it and how many stay pinned. | 200 |
| `PATCH /api/cockpit/bots/{id}` | Changes the recorded operator, or enables or disables. A changed operator answers with the new credential. | 200 |
| `POST /api/cockpit/bots/{id}/credential` | Rotates the credential and shows the new one once. | 200 |
| `DELETE /api/cockpit/bots/{id}` | Removes the bot. | 204 |

The days a superseded revision stays supported are `botRevisionGraceDays` of the panel's settings (`PUT /api/cockpit/settings`).

| 409 | When |
| --- | --- |
| `bot-exists` | Admitting other bytes under an `id` the catalog has. |
| `bot-slug-mismatch` | An update whose `id` is not the bot's. |
| `bot-digest-mismatch` | An approved version under another digest. |
| `bot-version-not-higher` | A version that does not rank above the approved one, the bytes of an older revision included. |

### D.2 A server

For the current server owner, on the server named by `X-Stellarr-Server`, as the other `/api/admin/` routes are. `{id}` is the bot's `appId`.

| Route | Does | Answer |
| --- | --- | --- |
| `GET /api/admin/bots` | Lists the admitted bots and, for each, this server's installation if it has one. | 200 |
| `POST /api/admin/bots/{id}/install` | Installs with at least one channel, in `channelIds` for its commands or `messageChannelIds` for messages of its own (*Proposed*). Asks for a fresh second step. | 200 with the installation, new or existing |
| `PUT /api/admin/bots/{id}/channels` | Replaces the selection of `channelIds`, of `messageChannelIds` (*Proposed*) or of both; one that is not named stays. Either may become empty (section 3). | 200 |
| `POST /api/admin/bots/{id}/accept` | Accepts the current revision, the recorded operator, or both. The request names what the owner saw. Asks for a fresh second step. | 200 |
| `DELETE /api/admin/bots/{id}` | Uninstalls. | 204 |

| 409 | When |
| --- | --- |
| `bot-not-ready` | Installing a bot that is disabled or was never paired. |
| `bot-installed` | Installing again with other channels: changing them is an edit. |
| `bot-version-changed` | Accepting a version that is no longer the current one. |
| `bot-operator-changed` | Accepting an operator that is no longer the recorded one. |

These codes are written with hyphens, as the instance's problem codes are. The codes of an invocation (C.2) are written with underscores. A channel that is no text channel of the server, a channel for something the bot has no permission for, and more than 100 channels to post in are a 400 that names the field. The install refusal is `bot-not-ready` so that it cannot be taken for the invocation's `bot_unavailable` (it was `bot-unavailable` until 2026-12-03).
