# Incoming webhook contract v1

*Status: confirmed on 2026-12-03 and implemented. Checked against `main` at `d53ac430` (2026-12-02) before the implementation, and corrected against the implementation on 2026-12-03 ([section 15](#15-as-built-2026-12-03)).* This document defines how an external sender posts a text message to one Stellarr channel with a single HTTPS request. It is split out of the [bot contract](BOT-CONTRACT.md) because it has no dependency on the bot gateway and is the first use case. Section 2 defines the *integration-authored message*, which the bot contract reuses.

> Statements carry a status where it matters, and every one is now **Decided**: chosen in the review of 2026-11-27, or marked Proposed until the review of 2026-12-03 confirmed it and set the bound on names ([section 14](#14-decisions-of-2026-12-03)). Nothing is Proposed or Open. A named *Alternative* is the option not taken, kept for its reason. Unmarked text is carried over from the original proposal. A statement marked *Implemented* was settled by the implementation where the reviews had said nothing: it describes what the code does and was put to no review.

## 1. Use case and participants

A CI job posts "Version 1.4 deployed" to #releases with one HTTPS request. The instance implements this directly. The sender only needs a secret URL and an HTTP client. There is no bot installation, worker process or SDK dependency. The bot repository can host example senders.

| Participant | Responsibility |
| --- | --- |
| Instance owner | Enables incoming webhooks in Cockpit and can disable every delivery on the instance. |
| Server owner | Creates a named webhook for one text channel under *Server settings → Integrations → Webhooks*, rotates its secret and deletes it. |
| Sender | Holds the secret URL and posts text. It learns nothing about the server beyond the status code. |
| Stellarr instance | Owns the webhook record, derives author and channel from it, stores the message and audits management actions. |

## 2. Integration-authored messages

A webhook post, a bot's reply and a message a bot posts of its own accord ([bot contract, section 5](BOT-CONTRACT.md#messages-of-its-own), *Proposed on 2026-12-25*) are all messages that no member wrote. This section defines them once.

**Author row (*Decided*).** `Messages.AuthorId` is a `RESTRICT` foreign key to `Users`, and permissions are evaluated only for enabled members of a server. An integration therefore gets an author row of the kind the Discord import already creates for its placeholders: an account with `Origin` set (`webhook` or `bot`; the only value today is `discord`), disabled, without a password or an address, a member of no server, and found by nobody (a friend request, a conversation, an invitation, a block or an `@mention` answers as for an account that is not there).

- One row per webhook, and one per bot installation. It holds no permission anywhere, so no route that takes a member (roles, overrides, kick, ban, ownership) can name it.
- `Username` is unique on the instance, so it is generated (`webhook:<id>`, `bot:<installationId>`) and never shown. The colon is what the Discord import's `discord:<id>` uses: registration allows no colon in a name (`accounts/register.rs`), so no account can hold or take such a name, and no text typed as a mention can spell it. The configured name is the row's `DisplayName`. It holds at most 64 UTF-8 bytes (section 3; [bot contract, section 2](BOT-CONTRACT.md#2-what-the-owners-approve)). Registration holds an account's display name to 64 UTF-16 units, and 64 bytes never come to more units than that, so an author row's name is no longer than a person's can be.
- Deleting the webhook or installation deletes the row when it authored nothing. Otherwise the row stays, with its last display name, for as long as a message refers to it. Once its last message is gone, housekeeping deletes the row, on an instance whose automatic cleanup is on (*Implemented*). A reinstall or a new webhook gets a new row.
- *Alternative:* a real server member with a bot flag, excluded route by route from member lists, mentions, direct messages, roles and moderation. It costs an exclusion in every such route and a test for each.

**Message marker (*Decided*).** The stored message carries an integration marker (kind, and for a bot reply the invoker and command, see the bot contract; a message a bot posts of its own accord has neither). Server and client both act on it:

| Concern | Behaviour |
| --- | --- |
| Label | The message shows the author's display name with a `webhook` or `bot` label that a member cannot set on their own messages. |
| Mentions | The server writes no inbox entries and queues no e-mail or push. The client does not style `@name` as a mention. |
| Whole-channel mentions | `Messages.GroupMention` is stored as 0, whatever anybody holds. The server stamps that column from what the author holds in the channel (`messages/post.rs`), and both the client's drawing of `@everyone`, `@here`, `@wszyscy` and `@obecni` and its notices follow the stamp, so a marked message calls on nobody. |
| Link previews | The message is never queued for unfurling and stores no cards. |
| GIFs | A text that is only the page link of a GIF, on GIPHY or on the instance's custom GIF provider, stays a link. For a member's message the client makes it a GIF from the text alone (`lib/messages/parts.ts`): every reader fetches a GIPHY GIF from GIPHY, and a custom provider's GIF from their own instance, which asks the provider. A marked message is exempt, so a sender cannot make readers contact a third party, or make the instance ask its provider. |
| Formatting | The text goes through the ordinary inline renderer (emphasis, code, bare `http(s)` links). A labelled link `[label](url)` renders as its literal text, so a sender cannot hide a destination behind a label. *Alternative:* render the text fully literal. |
| Length | Measured as ordinary messages are, in UTF-16 units after trimming Unicode white space from both ends. |
| Slow mode | Does not apply to the author row. Post times are written by the `Messages_PostTime_AfterInsert` trigger for every non-system message, so the trigger has to skip marked messages, which takes a migration that drops and recreates it (section 11). |
| Read markers | Counts as unread like any message. Nobody's read marker advances. |
| Edit and delete | Nobody edits it. A member with `manageMessages` in the channel deletes it like any other message. A bot reply is also deleted by the member who invoked it ([bot contract, section 4](BOT-CONTRACT.md#4-dispatch-and-reply)). |
| Other actions | Reply, thread, reactions and pin work as on any message, under the reader's permissions. The author's name opens a card of the integration, not an account's profile. |
| History, sync, search | An ordinary row of `Messages`: the journal and the full-text index see it. |

**Older clients (*Decided*).** The minimum client version is raised when the feature ships, so every admitted client shows the label. The browser build ships with the instance; the client gate has a version floor for the desktop client only, so the Android client needs one too (section 11). The API already sends an account's `origin`, but the web client does not read it, so no client shows a label today. A client released before the marker would show the message as an ordinary one from an ordinary-looking account: a webhook named after a member would be indistinguishable from that member there, and `@name` might be styled as a mention, though nobody is notified.

## 3. Granting access

- The instance owner enables incoming webhooks in Cockpit. The setting is off on a new instance.
- The current server owner creates a named webhook for one existing text channel under *Server settings → Integrations → Webhooks*. Each webhook gets its own id, secret and author row. The name is nonblank, up to 64 UTF-8 bytes (80 until 2026-12-03), the bound a bot's name has. **It holds no control character (*Decided* on 2026-12-03, after the implementation):** U+0000–U+001F and U+007F–U+009F are refused on creation and on rename, as they are in a bot's name and a recorded operator's. Directional characters pass.
- **Who may manage (*Decided*).** The current server owner only. Holding `manageServer` does not grant it. The same holds for bot installations.
- **Second step (*Decided*).** Creating a webhook, rotating its secret and enabling webhooks in Cockpit require a fresh second step under the active MFA policy, as an ownership hand-over does (`fresh::require` in `administration/ownership.rs`) and as installing an activity does in Cockpit. *Alternative:* no second step.
- Ownership transfer gives the new server owner management of existing webhooks. Their URLs keep working.
- **Limit per server (*Decided*).** 20 webhooks.
- **While the switch is off (*Implemented*).** Creating a webhook is refused, and nothing is delivered (section 5). Listing, renaming, rotating and deleting keep working, so an owner can clean up. Turning the switch off takes no second step.
- The routes are in [section 15](#15-as-built-2026-12-03).

## 4. Request

`POST /api/webhooks/{id}/{secret}` with `Content-Type: application/json` and a body such as `{"content":"Version 1.4 deployed"}`.

- **Secret in a header (*Decided*).** `POST /api/webhooks/{id}` with `Authorization: Bearer <secret>` is accepted as an equivalent form, for senders behind a proxy that logs URLs. *Alternative:* URL only.
- `content` is required: a string that is nonblank after trimming and at most 2,000 UTF-16 units (*Decided*; the original said 2,000 UTF-8 bytes, which is neither the measure ordinary messages use nor Discord's "up to 2000 characters"). The cap follows Discord's: an ordinary message here holds up to 20,000 units.
- The body is at most 16 KiB (*Decided*). The bundled Nginx admits 128 MiB, so the API enforces this limit itself.
- The request carries no session, no `X-Stellarr-Client` header and no cookies, and the route answers no CORS preflight.

**Discord compatibility (*Decided*).** The route shape and `content` follow Discord's [Execute Webhook](https://docs.discord.com/developers/resources/webhook#execute-webhook). Most existing senders also send fields this contract does not implement, so rejecting every unknown field would refuse them. They are handled as follows:

| Field or parameter | Handling |
| --- | --- |
| `username`, `avatar_url`, `tts`, `allowed_mentions`, `flags` | Accepted and ignored. The author and label always come from the webhook record. |
| `?thread_id`, `?with_components`, `?wait=false` | Accepted and ignored. |
| `?wait=true` | 200 with a minimal message object (`id`, `channel_id`, `content`). Discord answers with the created message, and a sender that parses that body breaks on a 204. |
| `embeds`, `components`, `poll`, `attachments`, `thread_name`, `applied_tags` | 400 naming the field, also when `content` is present, so that nothing a sender meant to show is dropped in silence. |
| `multipart/form-data`, `payload_json`, files | 415. A JSON body that names `payload_json` or `files` answers 415 too (*Implemented*). |
| `?wait` with a value other than `true` or `false` | 400 naming the parameter (*Implemented*). |
| `/slack` and `/github` suffixes | Not routed: 404. |
| Any other field | 400. |

## 5. Response and limits

| Outcome | Answer |
| --- | --- |
| Message committed | 204 with no body. Under `?wait=true`, 200 with the message object of section 4. |
| Invalid JSON, missing or invalid `content`, unsupported field | 400 with a problem document naming the field. |
| Unknown id, wrong secret, deleted or rotated webhook, webhooks disabled in Cockpit | 404, the same answer for each, compared in constant time. |
| Unsupported content type | 415. |
| Body over the limit | 413. |
| Rate limited | 429 with `Retry-After` in whole seconds. |

- Each accepted POST creates one message. The instance derives author and channel from the webhook record. The secret grants only posting to that channel.
- **Idempotency (*Decided*).** A sender may add `Idempotency-Key` (1–64 visible ASCII characters). Within 5 minutes, a repeat with the same key and the same `content` on the same webhook answers 204 without a second message, including after an instance restart. Under `?wait=true` the repeat answers 200 with the first message's object. The same key with a different `content` answers 409. Without the header every accepted POST is a new message, as in the original. As implemented: the 409 carries the code `idempotency-key-reused`; a key that is out of its bounds, or sent twice, answers 400 naming `Idempotency-Key`; and a repeat the key answers still counts as a post for the rate limit. *Alternative:* no idempotency.
- **Rate limits (*Decided*).** 30 posts per minute per webhook, and 30 failed lookups per minute per client address, each refused with 429 and `Retry-After`. The existing limiter counts per client address in a fixed window and sends no `Retry-After`, so this needs a limiter of its own. An address over the limit for failed lookups is refused before its id and secret are read, a correct secret included, until the minute is over (*Implemented*).

## 6. Lifecycle and revocation

- Rotation invalidates the old secret at once. Deleting the webhook or its channel revokes it. Disabling webhooks in Cockpit blocks every delivery on the instance while keeping the records. Check all of these inside the transaction that stores the message.
- A channel has no foreign key to its server and deletes cascade through triggers in `database/schema.sql`. The webhook table needs the same triggers for a deleted channel and a deleted server, so that the rule holds whichever code issues the delete. They are added by a migration, not in `schema.sql` (section 11).
- Stored messages keep their author and label after the webhook is gone (section 2).
- **Backups (*Decided*).** Restoring a backup restores the webhooks and verifiers it contains, including ones deleted or rotated since. The restore notes say so, and the post-restore step that already invalidates sessions and tokens disables incoming webhooks in Cockpit until the owner re-enables them. *Alternative:* document it only.

## 7. Secrets and logs

- The secret is high-entropy and generated by the instance. Show the URL only on creation or rotation and store only a verifier (a SHA-256 digest, as for the sign-in recovery codes in `RecoveryCodes.CodeHash`; the encryption recovery code that replaced the PIN is a different thing).
- The route parameter is named `secret` and is added to `SECRETS` in `http/secret_path.rs`, so request logs and the panel's buffer show `***`. The test that walks every route fails until the parameter is classified.
- The bundled Nginx writes no access log. A proxy the operator runs in front of the container logs what it logs: the reverse-proxy guide has to name the path to redact, which it does not do yet (section 11), and section 4's header form avoids the problem.

## 8. Audit

Enabling and disabling webhooks is recorded as the panel's other changes are: `panel::record` writes a line with the action `operator` to the audit of the instance's own server (`ServerAuditEntries`). `OperatorAuditEntries` is written by the CLI alone and is not used here. Creation, rename, rotation and deletion go to the audit of the server concerned, with the acting member, the webhook id and name, and the channel. Secrets and posted content are never recorded.

## 9. Outgoing webhooks

*Deferred.* Outgoing webhooks would send selected Stellarr events to an external HTTPS endpoint. They need their own event and channel grants, signed deliveries, delivery IDs and retry policy. Enabling incoming webhooks grants no event subscriptions. HTTP delivery of a bot's slash commands is a separate transport decision. The v1 bot connection uses WebSocket.

## 10. Acceptance cases

| Exercise | Observable result |
| --- | --- |
| Post to #releases, rotate the URL, retry the old URL | The channel contains exactly one message. The retry answers 404. |
| Post `@ada https://example.com [x](https://evil.example)` | One labelled message. Ada gets no inbox entry, e-mail or push. No preview card is stored. The labelled link shows as literal text. |
| Post with `username` and `avatar_url` | 204. The message shows the webhook's configured name. |
| Post with `embeds` | 400 naming `embeds`. No message. |
| Post with `content` and `embeds` together | 400 naming `embeds`. No message. |
| Post with `?wait=true` | 200 with `id`, `channel_id` and `content`. One message. |
| Create a twenty-first webhook on a server | Refused. The twenty existing ones keep working. |
| Create a webhook with a name of 65 bytes | Refused naming the bound. |
| Create a webhook, or rename one, with a control character in the name | Refused naming `name`. A directional character is accepted. |
| Sign in with a desktop or Android client older than the release that ships the label | The client gate refuses it and names the minimum version. |
| Post twice with the same `Idempotency-Key` and content, restarting the instance in between | One message, two 204 answers. |
| Exceed the per-webhook rate | 429 with `Retry-After`. No message. |
| Delete the channel, or disable webhooks in Cockpit, then post | 404. Re-enabling in Cockpit makes surviving webhooks work again. |
| Post as a signed-in member to the same route without the secret | 404. |
| Read the request log after a post | The secret segment is `***`. |
| Delete the webhook after it posted | The message stays with its author name and `webhook` label. No text typed as a mention names its author row. |
| Post `@everyone` and `@wszyscy` | One labelled message with both words as plain text. Nobody gets an inbox entry, e-mail or push. |
| Post nothing but the page link of a GIF (GIPHY's, or the instance's custom GIF provider's) | The message shows the link. No client contacts GIPHY for it, and the instance does not ask its provider. |
| Try to register an account named `webhook:<id>` | Refused: a colon is not a name character. |

## 11. Where this meets the current code

*This table describes `main` at `d53ac430`, before the implementation, and is kept as the record of what had to be built. Its "Today" column is no longer today's code. The schema came as several `MIGRATIONS` entries, since each added column is an entry of its own.*

| Area | Today | Needed |
| --- | --- | --- |
| Author | `Messages.AuthorId` → `Users`, `RESTRICT` | Author row per section 2, as `discord_import` makes placeholders. |
| Posting | Since `10208cdc`, `post::post` (`messages/post.rs`) is the entry other senders share. It admits a member with `sendMessages`, stamps group mentions from what the author holds and writes inbox entries; `post::announce` queues previews after the commit. The handler and the scheduled sender reach it through `PostQueue` (`messages/post/batch.rs`), which stores up to four waiting posts in one transaction. Server events call it inside a transaction of their own (`server_events/routes.rs`) | A variant that takes the webhook record instead of a member, stores `GroupMention` 0 and skips mentions, deliveries, previews, slow mode and the read marker. It takes a write of its own and does not join the queue (*Decided*), as server events already do. The checks of section 6 run in that transaction. |
| Rendering | `web/src/stellarr/lib/messages/inline.ts` linkifies, resolves mentions and renders labelled links from text alone; `lib/messages/parts.ts` makes a GIF of a text that is only the page link of a GIF (GIPHY's, or the custom provider's); the client ignores `origin` | The label, and an option driven by the marker: no mentions, labelled links literal, no GIF. |
| Message actions | Offered by whether the message is the reader's own and by `manageMessages`; the author's name opens an account's profile | A card of the integration for an author row. |
| Audit | The panel records through `panel::record` into `ServerAuditEntries`; only the CLI writes `OperatorAuditEntries` | A line through `panel::record` for the Cockpit switch. |
| Reverse-proxy guide | `docs/install/reverse-proxy-and-tls.md` says nothing about logs | Name `/api/webhooks/` as a path whose last segment is a secret. |
| Slow mode | `Messages_PostTime_AfterInsert` writes a post time for every non-system message | Skip marked messages. |
| Rate limiting | `http/rate_limit.rs`: per address (uploads per account), fixed window, 429 without `Retry-After` | A per-webhook limiter with `Retry-After`. |
| Secrets in paths | `http/secret_path.rs` lists `asset_key`, `code`, `path` and `request_id` | Add `secret`. |
| Schema | `database/schema.sql` is the baseline of a new database. Since `c361fecf` every later change is an entry in `MIGRATIONS` (`database/schema.rs`), applied once under `user_version`. Cascades are by trigger | One new `MIGRATIONS` entry: tables for webhooks and idempotency keys with their triggers, and `Messages_PostTime_AfterInsert` dropped and recreated to skip marked messages. Housekeeping purges expired keys. |
| Client versions | `http/client_gate.rs` compares a reported version against a floor for the desktop client only | Raise that floor to the release that shows the label, and add a floor for the Android client. |
| Requests without a browser | The client gate covers only the sign-in and session paths (`GATED_PATHS` in `http/client_gate.rs`), and `http/pipeline.rs` refuses a cross-site request only when it carries a session cookie | Nothing: a sender with no cookie and no `X-Stellarr-Client` reaches the route. |

## 12. Decisions of 2026-11-27

| Question | Section | Decision |
| --- | --- | --- |
| Older clients | 2 | The minimum client version is raised when the feature ships. |
| Who may manage webhooks | 3 | The server owner only. |
| Limit per server | 3 | 20 webhooks. |
| Discord compatibility | 4 | Kept, with the table of section 4. |
| `?wait=true` | 4, 5 | 200 with a minimal message object. |
| Unsupported fields such as `embeds` | 4 | 400 naming the field, also beside `content`. |
| Rate limits | 5 | 30 posts a minute per webhook and 30 failed lookups a minute per address, with `Retry-After`. |
| How a post is stored | 11 | A write of its own, outside `PostQueue`. |

Nothing in this document is *Open* after these. The statements then marked Proposed were confirmed on 2026-12-03 ([section 14](#14-decisions-of-2026-12-03)).

## 13. Checked against `main` at `d53ac430` (2026-12-02)

128 commits landed after `c120fcaa`. These statements changed since, or were wrong then:

| Change | Section | What landed, or what the code says |
| --- | --- | --- |
| A marked message calls on no whole channel | 2, 10 | `1bfdc793` added `@everyone` and `@here`, stamped on the message from what its author holds. |
| A marked message that is a GIPHY link stays a link | 2, 10 | The client makes that GIF from the text alone. |
| Generated usernames carry a colon | 2, 10 | The Discord import's placeholders do, and registration refuses one. |
| Other actions on a marked message; a bot reply's invoker may delete it | 2 | Decided for the bot contract on 2026-12-02. |
| The Cockpit switch is recorded through `panel::record` | 8 | Only the CLI writes `OperatorAuditEntries`. |
| The posting entry is `post::post`, with a precedent outside the queue | 11 | `10208cdc` split the channel post; server events use it in their own transaction. |
| The reverse-proxy guide does not yet name the path | 7, 11 | It has no passage on logs. |

The bot contract ships with this one or after it ([bot contract, section 8](BOT-CONTRACT.md#8-channel-webhooks)), and section 2 was confirmed with it on 2026-12-03.

## 14. Decisions of 2026-12-03

Every statement that was still marked Proposed was confirmed as written, and one bound changed.

| Question | Section | Decision |
| --- | --- | --- |
| The author row; the message marker with its table | 2 | Confirmed. |
| Webhook names | 2, 3 | 64 UTF-8 bytes, down from 80, as a bot's name is. |
| Control characters in a webhook name | 3 | Refused. Decided after the implementation, which had accepted them. |
| Second step | 3 | Confirmed. |
| The secret in a header; `content` in UTF-16 units; a body of 16 KiB | 4 | Confirmed. |
| Idempotency | 5 | Confirmed. |
| Backups | 6 | Confirmed: a restore disables incoming webhooks until the instance owner enables them again. |

Nothing in this document is *Open* or awaits confirmation.

## 15. As built (2026-12-03)

The implementation followed the decisions above. Where this document said nothing and the code had to choose, the text now says what was built and marks it *Implemented*. None of these rows was put to a review.

| Change | Section | What was built |
| --- | --- | --- |
| Housekeeping deletes an author row whose last message is gone | 2 | Only on an instance whose automatic cleanup is on. |
| Management while the switch is off | 3 | Creating is refused with 409 `webhooks-disabled`; the rest keeps working. |
| `payload_json` or `files` in a JSON body; a `?wait` that is neither `true` nor `false` | 4 | 415; 400 naming the parameter. |
| The code of a reused key; a malformed key; a repeat counts for the rate | 5 | `idempotency-key-reused`; 400 naming `Idempotency-Key`. |
| A limited address is refused before the lookup | 5 | Also with a correct secret. |
| The schema is several `MIGRATIONS` entries | 11 | One for the tables and triggers, and one for each added column. |
| The management routes | below | Section 3 gave their effects and no addresses. |

**Management routes (*Implemented*).** For the current server owner, on the server named by `X-Stellarr-Server`, as the other `/api/admin/` routes are.

| Route | Does | Answer |
| --- | --- | --- |
| `GET /api/admin/webhooks` | Lists the server's webhooks, the limit, and whether the instance's switch is on. No secret is listed. | 200 |
| `POST /api/admin/webhooks` | Creates a webhook from a name and a channel and shows its URL once. Asks for a fresh second step. | 201 with the URL |
| `PATCH /api/admin/webhooks/{id}` | Renames it. | 200 |
| `POST /api/admin/webhooks/{id}/rotate` | Replaces the secret and shows the new URL once. Asks for a fresh second step. | 200 with the URL |
| `DELETE /api/admin/webhooks/{id}` | Deletes it. | 204 |

Creating answers 409 with the code `webhooks-disabled` while the instance's switch is off, and with `webhook-limit` for a twenty-first webhook. The switch itself is `incomingWebhooksEnabled` of the panel's settings (`PUT /api/cockpit/settings`), for the instance owner. The card of a webhook's author row is read from `GET /api/integrations/{id}` ([bot contract, C.6](BOT-CONTRACT.md#c6-the-reply-in-the-client)).
