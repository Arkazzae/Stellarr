# GIF providers

GIFs in Stellarr come from one provider per instance: the GIF search in the message field, GIFs in messages, and activities that declare `media.gifs` all use it. The provider is either **GIPHY**, built in, or a **custom provider**: any HTTP service that speaks the [provider protocol](#provider-protocol-v1) below.

This page has two parts. The first is for the operator who chooses and configures a provider. The second is for a developer who writes a custom provider.

## The two provider types

| | GIPHY | Custom provider |
| --- | --- | --- |
| Who contacts the provider | Each member's browser, directly | This Stellarr server only |
| The key | A public web key, handed to every signed-in member's browser | Optional; a secret that never leaves the server |
| What the provider learns | Each member's IP address, searches, the GIFs they see and send, a random browser identifier, and the instance's address | Searches, the member's interface language and GIF ids, all from the server's address, not which member asked |
| Media | Loaded by browsers from GIPHY | Fetched by the server, checked, and served to browsers from the instance |
| Member's own switch | Each member can turn GIPHY off under **Settings → Privacy**; GIFs then show as links | None: members' browsers never contact the provider |
| Attribution | GIPHY's mark, as GIPHY requires | The provider's own `attribution`, if it gives one |

GIPHY's terms require browsers to call it directly and forbid proxying or storing its media, so Stellarr keeps it that way. A custom provider works the other way round: browsers ask their own instance, and the server asks the provider.

## Set up a provider in Cockpit

Open **Cockpit → Integrations**. The **GIFs** card has two fields, a connection test, and the switch.

1. **Provider.** Type an address and select **Save**. The server recognises it once, when you save:

   | You type | Stellarr recognises |
   | --- | --- |
   | `giphy`, `giphy.com`, `www.giphy.com` or `api.giphy.com`, in any letter case, with or without `https://` and a path | GIPHY |
   | Any other `https://host[:port][/path]`, or `http://…` | A custom provider. The server reads `{address}/v1/provider` and keeps the provider only if the answer is a valid manifest (see [the protocol](#provider-protocol-v1)). |
   | Nothing | No provider is chosen. GIPHY still applies while a GIPHY key is saved; without one, the instance offers no GIFs. |

   Under the field, the card says what was recognised: GIPHY, or the custom provider's name with the hosts its media is fetched from. If the address is not one of the forms above, or no valid manifest came back, the card says why beside the field and keeps the previous provider. Matching GIPHY is by exact host, so `giphy.example.com` is a custom provider.

2. **Key.** The field always edits the key of the provider that is saved, not of an address you have typed but not saved yet.
   - **GIPHY** needs a key. It is the `giphy.api-key` secret. Every signed-in member's browser receives it, so treat it as public.
   - **A custom provider** may need none. Its key is the `gifs.custom.api-key` secret. Save the provider's address first, then enter its key. The server sends it as `Authorization: Bearer <key>` with searches and GIF lookups, and nothing else sees it.

   A key belongs to its provider. When you save the address of another custom provider (another scheme, host or port), or switch away from a custom provider, its key is cleared and the field is empty again.

   Both GIF keys are set in Cockpit or with [`stellarr secrets set`](cli.md#secrets) only. Neither has a `.env` variable: `STELLARR_GIPHY_API_KEY` is no longer read, so a GIPHY key that was only in `.env` has to be entered once here (see [Upgrading](../install/upgrading.md#the-giphy-key-is-no-longer-read-from-env)).

3. **Test connection.** For GIPHY, the server makes one request to GIPHY with the key. For a custom provider, it reads the manifest again, stores it afresh, and makes one search with `limit=1`. The result, or the provider's refusal, appears under the button. GIPHY can be tested only once its key is set.

4. **Offer GIFs in the web client.** The switch turns GIFs on or off for the whole instance, whichever provider is chosen. It needs a GIPHY key when the provider is GIPHY; a custom provider can be switched on without one. Open tabs see the change once they are reloaded.

Changing the provider or a key may ask for a fresh second step, like the other [sensitive Cockpit changes](cockpit.md#access-control-and-mfa-enforcement).

## Limits in this version

- **One provider per instance.** Choosing another replaces the first.
- **GIF and WebP only.** Protocol 1 has no MP4 or other video renditions.
- **No environment variables.** A custom provider is configured in Cockpit only, and neither GIF key has a `.env` fallback.
- **Bounded media.** Stellarr refuses a preview over 4 MiB, a full rendition over 8 MiB and a still frame over 2 MiB.

## GIFs in messages

A GIF sent from the picker is an ordinary message whose whole text is the GIF's page address: GIPHY's page for a GIPHY GIF, or the custom provider's `link` with the id filled in, for example `https://gifs.example.com/g/a1B2c3`.

Clients show such a message as a GIF when its text matches the link of the instance's current custom provider and a member wrote it. Webhook and bot messages stay links, as GIPHY links from them already do. Stellarr does not build a link preview for these addresses.

Because the GIF is decided from the text when a message is shown, switching provider changes old messages too: GIFs from a provider that is no longer the instance's show as ordinary links, which lead to the provider's page. Switching back to the same provider (with the same `link`) shows them as GIFs again.

## Activities

Activities that declare [`media.gifs`](../sdk/media-and-publishing.md) search and load GIFs through the instance's provider, whichever it is, without learning which one it is. With a custom provider, GIPHY's mark is not shown, no GIPHY analytics are sent, and a member's GIPHY switch does not apply.

## Provider protocol v1

A custom provider is an HTTP service with three JSON endpoints. Stellarr calls them from the server; members' browsers never do.

- `{base}` is the address the operator typed, without a trailing slash. It may have a path: with `https://example.com/gifs`, the manifest is `https://example.com/gifs/v1/provider`.
- Every answer is JSON in UTF-8.
- When the operator set a key, every search and GIF lookup carries `Authorization: Bearer <key>`. The manifest is read without it, and requests for media never carry it.
- `{base}` may use `http:` (for example on a private network); everything else the protocol names, except media on the host of `{base}`, is `https:`.

### `GET /v1/provider`

The manifest. Stellarr reads it when the operator saves the address and on every connection test, always without the key: the operator enters a key only after the provider is saved, and a mistyped address must not receive one. A provider that wants a key here cannot be saved.

```http
GET /v1/provider HTTP/1.1
Host: gifs.example.com
Accept: application/json
```

```http
HTTP/1.1 200 OK
Content-Type: application/json; charset=utf-8

{
  "protocol": 1,
  "name": "My GIFs",
  "link": "https://gifs.example.com/g/{id}",
  "mediaHosts": ["cdn.example.com"],
  "attribution": { "text": "My GIFs", "url": "https://gifs.example.com" }
}
```

| Field | Required | Rule |
| --- | --- | --- |
| `protocol` | yes | The integer `1`. Anything else is refused as unsupported. |
| `name` | yes | 1 to 40 characters after trimming. Cockpit shows it to the operator. |
| `link` | yes | An `https:` URL template with `{id}` exactly once, in the path or the query, never in the host. It is the address of one GIF's page, and a GIF in a chat message is this link with the id filled in. Its host may not be `giphy.com` or `www.giphy.com`. |
| `mediaHosts` | no | 0 to 8 host names, in lower case, without scheme, port or path. Media may come from these hosts and from the host of `{base}`. |
| `attribution` | no | `text`, 1 to 60 characters, and an optional `https:` `url`. |

A manifest that breaks a rule is refused as a whole, and the operator sees why.

### `GET /v1/search`

A page of GIFs for a query, or the provider's popular list.

| Parameter | Value |
| --- | --- |
| `q` | The query, at most 50 characters. Absent or empty asks for the popular list. |
| `locale` | The member's interface language: `en`, `pl` or `de`. **Test connection** in Cockpit sends neither `q` nor `locale`, so answer without them too. |
| `offset` | `0` to `4999`. |
| `limit` | `1` to `50`. |

```http
GET /v1/search?q=cat&locale=en&offset=0&limit=24 HTTP/1.1
Host: gifs.example.com
Accept: application/json
Authorization: Bearer 3f9c1e…
```

```http
HTTP/1.1 200 OK
Content-Type: application/json; charset=utf-8

{
  "items": [
    {
      "id": "a1B2c3",
      "alt": "a cat falls off a table",
      "width": 480,
      "height": 270,
      "preview": { "url": "https://cdn.example.com/a1B2c3.200.webp" },
      "full": { "url": "https://cdn.example.com/a1B2c3.webp" },
      "still": { "url": "https://cdn.example.com/a1B2c3.jpg" }
    }
  ],
  "offset": 0,
  "total": 1
}
```

`offset` echoes the request and `total` is how many GIFs the query has in all, so Stellarr knows whether there is another page. An item that breaks a rule of [the GIF object](#the-gif-object) is dropped and the rest of the page is kept. A `still` that breaks a rule is ignored instead, and its GIF is kept without one.

### `GET /v1/gifs/{id}`

One GIF, as in a search answer, or `404` when there is no such GIF.

```http
GET /v1/gifs/a1B2c3 HTTP/1.1
Host: gifs.example.com
Accept: application/json
Authorization: Bearer 3f9c1e…
```

```http
HTTP/1.1 200 OK
Content-Type: application/json; charset=utf-8

{
  "id": "a1B2c3",
  "alt": "a cat falls off a table",
  "width": 480,
  "height": 270,
  "preview": { "url": "https://cdn.example.com/a1B2c3.200.webp" },
  "full": { "url": "https://cdn.example.com/a1B2c3.webp" },
  "still": { "url": "https://cdn.example.com/a1B2c3.jpg" }
}
```

### The GIF object

| Field | Required | Rule |
| --- | --- | --- |
| `id` | yes | 1 to 64 characters from `A-Z a-z 0-9 _ -`. Stable: the same id is always the same GIF, because messages keep it. |
| `alt` | no | A description for people who cannot see the image. Cut at 300 characters. |
| `width`, `height` | yes | Positive integers: the size of `full`. |
| `preview.url` | yes | A rendition about 200 pixels wide, for the picker. |
| `full.url` | yes | A rendition up to about 480 pixels wide, for messages. |
| `still.url` | no | One frame, shown to people who asked for reduced motion. |

A media URL is `https:` without credentials, and its host is the host of `{base}` or one of `mediaHosts`. On the host of `{base}` it may also use the scheme and port of `{base}`. Media requests carry no key, so media must be readable without one.

Stellarr decides the type of every image from its bytes, never from the `Content-Type` the provider sends:

| Rendition | Formats | Largest size |
| --- | --- | --- |
| `preview` | GIF or WebP | 4 MiB |
| `full` | GIF or WebP | 8 MiB |
| `still` | GIF, WebP, PNG or JPEG | 2 MiB |

### Status codes

| Status | Meaning to Stellarr |
| --- | --- |
| `200` | The answer. |
| `401`, `403` | The key was refused (searches and GIF lookups). The connection test says so. |
| `404` | No such GIF (`/v1/gifs/{id}` only). |
| `429` | Asked too often. Members see that GIFs are rate limited. |
| Anything else | A failure. Members see that GIFs could not be loaded. |

### Check your provider

Before giving the address to an operator, read the three endpoints the way Stellarr does:

```bash
base=https://gifs.example.com
key=3f9c1e…   # leave out the header on the last two if your provider needs no key
curl -fsS "$base/v1/provider"   # always read without the key
curl -fsS -H "Authorization: Bearer $key" "$base/v1/search?q=cat&locale=en&offset=0&limit=1"
curl -fsS -H "Authorization: Bearer $key" "$base/v1/gifs/a1B2c3"
```

Then save the address in **Cockpit → Integrations** and select **Test connection**: it reads the manifest and makes one search with the saved key, the way members' searches will.
