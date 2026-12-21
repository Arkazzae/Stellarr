# Channel GIFs

Choose **GIF** alongside emoji. In a window narrower than 768 px or with touch input, choose **+ → GIF**. A blank search shows trending results. Type to search, then press Down to focus the grid. Arrow keys move between tiles. Enter on a tile or a click sends immediately. Escape dismisses the picker. A successful send clears the reply target and keeps the existing draft, even when it contains exactly the same URL. On failure, review the channel before retrying.

Desktop sends the provider’s page URL through the normal channel post or reply. It resolves up to four literal GIF links in each channel message. Code, hidden Markdown targets and messages containing spoiler delimiters do not trigger GIF requests. Private conversations stay outside this path. Select a loaded GIF to open the native gallery. An unavailable GIF falls back to the link confirmation dialog.

## Privacy and providers

- The instance chooses the provider through `GET /api/config/gifs`. With a custom provider, the authenticated instance serves searches, metadata and media through `/api/gifs/`. Desktop never connects directly to that provider. A credit with a link opens the usual confirmation dialog.
- If the instance uses GIPHY, open account preferences to enable or disable it. Desktop reads `privacy.giphy` from `/api/me/settings` before enabling access and rechecks it for each automatic lookup, preview or search. An unset choice defaults to on after a successful settings read, as on the web. A failed read blocks automatic contact. Saving updates only the privacy section and preserves other fields in it.
- When enabled, the device sends GIPHY the search term and language for nonempty searches, or a GIF identifier to resolve a channel link. The service and its media hosts can see the device’s network address. A separate HTTPS client has no Stellarr session headers, cookies, referrer or redirects. When disabled, select a GIPHY channel link and choose **Load once from GIPHY** for a single explicit gallery lookup. This leaves the account switch off.
- The [bundled attribution](../crates/client/src/images/giphy.png) is the original PNG from `GIPHY_MARK` in [the web picker](../../web/src/stellarr/components/room/composer/GifBrowser.tsx). Desktop does not implement web analytics callbacks or a GIPHY customer identifier. Live provider integration remains unverified.

## Limits and checks

Searches use 24 results, a 50-character query limit and a 280 ms typing pause. Changing the query supersedes the last request. Closing the picker, leaving a channel or losing foreground visibility cancels pending browsing work. An already running decoder finishes under a single permit. The picker retains media for visible tiles, reloading on return.

Preview downloads are limited to 2 MiB, full downloads to 16 MiB. The longest decoded side is 160 or 480 pixels respectively. The gallery decoder limits animations to 96 frames, 24 million aggregate source pixels and about 15 frames per second. Oversized animations fall back to their first frame. The scene starts dropping extra frames at 32 MiB of retained GIF pixels and caps those pixels at 36 MiB. This excludes decoder scratch space, incoming results and the rendering atlas. Reduced motion requests a still rendition when available and decodes only one frame on fallback.

Run from `desktop/`. These tests use synthetic pictures and loopback HTTP. They do not measure network latency to a real provider or GPU frame rates.

```sh
cargo test --locked -p stellarr-client -p stellarr-demo --lib gifs -- --nocapture
cargo test --locked -p stellarr-client --test wire
cargo test --locked -p stellarr-demo --lib gif_cost -- --ignored --nocapture
STELLARR_GIF_PREVIEW=1 STELLARR_PREVIEW_DIR="$TMPDIR" cargo test --locked -p stellarr-demo --lib preview_embeds -- --ignored
```

The synthetic 12-frame, 200 × 150 GIF uses 921,600 bytes after scaling to 160 × 120. Reduced motion uses 76,800 bytes. The separate scene benchmark compares recording commands over 10,000 ordinary rows with the provider disabled and enabled, then draws a synthetic picker over a short conversation. The picker fixture supplies unscaled 280 × 168 stills, so its retained bytes differ from the network decoder’s output.
