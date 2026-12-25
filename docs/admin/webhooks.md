# Incoming webhooks

An incoming webhook lets a script, a CI job, or another service post a text message to one channel with a single HTTPS request. The sender needs only a secret URL and an HTTP client: no account, no bot, and no software to install.

```bash
curl -X POST "https://chat.example.com/api/webhooks/<id>/<secret>" \
  -H "Content-Type: application/json" \
  -d '{"content":"Version 1.4 deployed"}'
```

A successful post answers `204` with no body, and the text appears in the webhook's channel.

| Who | What they do |
| --- | --- |
| Instance owner | Turns incoming webhooks on or off for the whole instance in [Cockpit](cockpit.md). |
| Server owner | Creates, renames, rotates, and deletes the webhooks of their server. |
| Sender | Holds the URL and posts text. It learns nothing about the server beyond the status code. |

## Turn the feature on in Cockpit

Incoming webhooks are **off on a new instance**. While they are off, a server owner cannot create a webhook and every post to an existing one answers `404`.

1. Sign in as the instance owner and open **Cockpit → Integrations**.
2. Switch on the incoming webhooks setting.
3. Complete the second step Cockpit asks for. Turning the feature on requires a fresh second step under the instance's [MFA policy](account-security.md#instance-mfa-policy-operators).

Turning the switch off blocks every delivery on the instance but keeps the webhook records. Turning it on again makes the surviving webhooks work again with the same URLs. See [Stellarr Cockpit](cockpit.md#pages).

## Create a webhook

Only the **owner of the server** can manage its webhooks. Holding `manageServer` is not enough. When ownership of a server is transferred, the new owner takes over its webhooks and their URLs keep working.

1. Open **Server settings → Integrations → Webhooks**.
2. Choose **Create**, enter a name, and pick one text channel.
3. Complete the second step when asked.
4. Copy the URL and store it where the sender can read it.

| Rule | Value |
| --- | --- |
| Channel | One existing text channel per webhook |
| Name | Not blank, up to 64 bytes in UTF-8 (a name in accented or non-Latin letters holds fewer than 64 characters), with no control character |
| Per server | Up to 20 webhooks. A twenty-first is refused and the existing ones keep working. |

> [!IMPORTANT]
> Stellarr shows the URL **once**, when you create the webhook or rotate its secret, and stores only a verifier. If you lose it, rotate the secret to get a new URL.

The URL has the form `https://<your-domain>/api/webhooks/<id>/<secret>`.

## How a message looks to members

The message shows the webhook's name with a `webhook` label that members cannot put on their own messages. Name and channel always come from the webhook record, whatever the request says.

- **No notifications.** `@name`, `@everyone`, `@here`, `@wszyscy`, and `@obecni` stay plain text. Nobody gets an inbox entry, an email, or a push notification, and the text is not styled as a mention.
- **No previews.** Stellarr does not fetch link previews for the message. A text that is only a GIPHY page link, or the link of a GIF from the instance's [custom GIF provider](gif-providers.md), stays a link and is not turned into a GIF.
- **Links.** Plain `http(s)` addresses render as in any message. A labelled link such as `[label](https://example.com)` shows as that literal text, so a sender cannot hide the destination behind a label.
- **No edits.** Nobody can edit the message. A member with `manageMessages` in the channel can delete it like any other message.
- **Everything else is ordinary.** Members can reply, open a thread, react, and pin it under their own permissions. The message counts as unread, is found by search, and is kept in history. Slow mode does not apply to webhooks. The webhook's name opens a card for the integration, not a profile.

No account can be found, mentioned, messaged, or added to a server under a webhook's name.

### Formatting

The text of a webhook, and of a [bot](bots.md), is formatted as a member's message is:

| Write | Members see |
| --- | --- |
| `**strong**` or `__strong__` | Bold text |
| `*emphasis*` or `_emphasis_` | Italic text. Underscores inside a word, as in `snake_case`, stay as they are. |
| `~~strike~~` | Text struck through |
| `\|\|spoiler\|\|` | Text hidden until a member clicks it |
| `` `code` `` | Code in a line. Nothing inside it is formatted. |
| ` ``` ` on a line of its own, before and after | A block of code. A language after the first one, such as ` ```js `, colors it. |
| `https://example.com/build/7` | An address members can click |
| `:name:` | An emoji of this server by that name, if there is one |

Line breaks and blank lines stay. There is nothing else: `#` headings, lists, quotes, tables and HTML show as the characters you sent.

To show one of these characters as it is, put a backslash before it: `\*`, `\_`, `\~`, `\|`, `` \` ``, `\:` and `\\`. `https\://example.com` shows an address without making it a link. Do this to text that somebody else wrote, such as a commit message or a file name, or it can turn half your message italic. In JSON the backslash itself is doubled: `{"content":"\\*not italic\\*"}`. For Node.js, `escapeText` from the [bot SDK](../sdk/bots.md#formatting) does it for a whole text, and it works for a webhook too.

> [!NOTE]
> A webhook that carries the name of a member is still labelled `webhook`, but clients older than the release that introduced the label show it as an ordinary message. Stellarr raises the minimum client version when the feature ships, so clients that cannot show the label are refused at sign-in.

## Request reference

Send `POST` with `Content-Type: application/json` and a body such as `{"content":"Version 1.4 deployed"}`. The request needs no session, no cookies, and no `X-Stellarr-Client` header. The route does not answer CORS preflight requests, so call it from a server or a CI job, not from a web page.

### The secret

| Form | Request |
| --- | --- |
| In the URL | `POST /api/webhooks/<id>/<secret>` |
| In a header | `POST /api/webhooks/<id>` with `Authorization: Bearer <secret>` |

Both forms are equivalent. Prefer the header when a proxy in front of Stellarr logs URLs; see [Keep the URL secret](#keep-the-url-secret).

### Body

| Field | Rule |
| --- | --- |
| `content` | Required. A string that is not blank after trimming white space from both ends, and at most **2,000 UTF-16 units** (an emoji outside the basic plane counts as two). |
| Body size | At most **16 KiB**. Larger bodies answer `413`. |

Other fields are handled as described in [Discord compatibility](#discord-compatibility).

### Query parameter and header

| Name | Effect |
| --- | --- |
| `?wait=true` | Answers `200` with a small JSON object (`id`, `channel_id`, `content`) instead of `204`, for senders that read the response. |
| `Idempotency-Key` | Optional, 1 to 64 visible ASCII characters. Within 5 minutes, a repeat with the same key and the same `content` on the same webhook answers `204` without a second message, even after the instance restarts. With `?wait=true` the repeat answers `200` with the first message's object. The same key with a different `content` answers `409`. Without the header every accepted post is a new message. |

### Responses

| Outcome | Status |
| --- | --- |
| Message stored | `204` with no body (`200` with the message object under `?wait=true`) |
| Invalid JSON, missing or invalid `content`, or an unsupported field | `400` with a problem document naming the field |
| Unknown id, wrong secret, deleted or rotated webhook, deleted channel, or webhooks switched off in Cockpit | `404`, the same answer for each |
| `Idempotency-Key` reused with a different `content` | `409` |
| Unsupported content type | `415` |
| Body over 16 KiB | `413` |
| Rate limited | `429` with `Retry-After` |

The `404` is deliberately the same for every cause, so a sender cannot tell a wrong secret from a switched-off instance. If a webhook that worked stops, check in this order: the Cockpit switch, whether the webhook still exists, whether its secret was rotated, and whether its channel was deleted.

### Example: a shell step

```bash
curl --fail-with-body -X POST "$STELLARR_WEBHOOK_URL" \
  -H "Content-Type: application/json" \
  -H "Idempotency-Key: deploy-$BUILD_ID" \
  -d '{"content":"Version 1.4 deployed"}'
```

### Example: GitHub Actions

Store the URL as a repository secret named `STELLARR_WEBHOOK_URL` and read it in a step:

```yaml
- name: Tell the team
  env:
    STELLARR_WEBHOOK_URL: ${{ secrets.STELLARR_WEBHOOK_URL }}
  run: |
    curl --fail-with-body -X POST "$STELLARR_WEBHOOK_URL" \
      -H "Content-Type: application/json" \
      -H "Idempotency-Key: release-${{ github.run_id }}-${{ github.run_attempt }}" \
      -d '{"content":"Version 1.4 deployed"}'
```

Under the header form, keep only the secret in `STELLARR_WEBHOOK_SECRET` and post to `https://chat.example.com/api/webhooks/<id>` with `-H "Authorization: Bearer $STELLARR_WEBHOOK_SECRET"`.

## Discord compatibility

The route and the `content` field follow Discord's *Execute Webhook*, so many Discord senders work when you replace their URL with the Stellarr one. Stellarr implements only text, and it refuses what it cannot show rather than dropping it in silence.

| Field or parameter | What Stellarr does |
| --- | --- |
| `content` | Posted, within the limits above. |
| `username`, `avatar_url`, `tts`, `allowed_mentions`, `flags` | Accepted and ignored. The name and label always come from the webhook. |
| `?thread_id`, `?with_components`, `?wait=false` | Accepted and ignored. |
| `?wait=true` | `200` with `id`, `channel_id`, and `content`. Discord returns the whole message, so a sender that reads more fields than these will not find them. |
| `embeds`, `components`, `poll`, `attachments`, `thread_name`, `applied_tags` | `400` naming the field, even when `content` is present, so that nothing the sender meant to show is lost unnoticed. |
| `multipart/form-data`, `payload_json`, files | `415`. Stellarr webhooks carry no attachments. |
| Any other field | `400`. |
| `/slack` and `/github` URL suffixes | Not supported. They answer `404`. Point those senders at a plain JSON request instead. |

## Rate limits

| Limit | Value |
| --- | --- |
| Posts | 30 per minute per webhook |
| Failed lookups (unknown id or wrong secret) | 30 per minute per client address |

A request over either limit answers `429` with a `Retry-After` header in whole seconds. Wait that long before the next attempt and no message is created for the refused request. Behind a reverse proxy, set `STELLARR_TRUSTED_PROXIES` so that the failed-lookup limit counts the sender's address and not the proxy's; see [Client addresses](../install/reverse-proxy-and-tls.md#client-addresses).

## Rotate and delete

- **Rotate** in **Server settings → Integrations → Webhooks** gives the webhook a new secret and URL and needs a fresh second step. The old URL stops working at once and answers `404`.
- **Rename** changes the webhook's name. It needs no second step.
- **Delete** revokes the webhook. Deleting its channel or its server does the same.

Messages a webhook already posted stay in the channel with their author and the `webhook` label, whether you rotate or delete the webhook. After a delete they keep the webhook's last name.

If the Cockpit switch is off, you can still list, rename, rotate, and delete webhooks to clean up, but you cannot create one.

## Keep the URL secret

The secret in the URL is a credential: anyone who has the URL can post to that channel as the webhook, and nothing else. It cannot read messages or reach any other channel.

- Treat it like a password. Keep it in a secret store or a CI secret, not in a repository, a chat message, or a screenshot.
- Stellarr masks the secret in its own request logs and in the Cockpit **Logs** buffer.
- A reverse proxy that you run may log the full path. Either [keep the path out of its access log](../install/reverse-proxy-and-tls.md#keep-webhook-urls-out-of-proxy-logs) or send the secret in the `Authorization` header.
- Rotate the URL as soon as you suspect it has leaked, and after a [restore](backups.md#restoring-a-backup).

## Audit

Creating, renaming, rotating, and deleting a webhook is recorded in the audit log of the server concerned, with the member who acted, the webhook's id and name, and the channel. Turning incoming webhooks on or off in Cockpit is recorded as an `operator` entry in the audit log of the instance server. Secrets and posted text are never recorded.
