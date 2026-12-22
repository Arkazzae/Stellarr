# GIFs

Choose **GIF** beside the emoji button in a channel or a thread. In a window narrower than 768 px or with touch input, choose **+ → GIF**. `/gif` with a few words opens the picker with those results. A blank search shows trending results. Type to search, then press Down to focus the grid. Arrow keys move between tiles. Enter on a tile or a click sends immediately. Escape dismisses the picker; what you searched for is still there when you open it again. A successful send clears the reply target and keeps the draft. On failure, look at the channel before retrying.

The app sends the address of the GIF's page as an ordinary message or reply. A message that is such an address and nothing else shows the GIF, in channels, threads and private conversations alike. An address inside other words, in code or behind a spoiler stays a link, and nothing is asked of the provider for it. Select a GIF to open it in the viewer. The picker itself is there for channels and threads only.

## Privacy and providers

- The instance chooses the provider through `GET /api/config/gifs`. With a provider of the instance's own, the instance serves searches, metadata and media through `/api/gifs/`, and the app never connects to that provider. A credit with a link opens its page in the browser and leaves the picker open.
- If the instance uses GIPHY, each account can switch it off in the settings. The app reads `privacy.giphy` from `/api/me/settings` before enabling access and checks it again for each automatic lookup, preview or search. An unset choice counts as on once the settings have been read, as on the web. A failed read blocks automatic contact. Saving changes only that field of the privacy section.
- While it is on, the device sends GIPHY the search words and language, or a GIF's identifier to show one in a message. GIPHY and its media hosts can see the device's network address. The requests go through an HTTPS client of their own, without Stellarr session headers, cookies, referrer or redirects.
- While it is off, a GIPHY address in a message shows a card in place of the GIF. **Pokaż GIF** on it loads that one GIF for as long as the conversation is open and leaves the switch off.
- The [bundled mark](../crates/client/src/images/giphy.png) is the original PNG from `GIPHY_MARK` in [the web picker](../../web/src/stellarr/components/room/composer/GifBrowser.tsx). The app has none of the web's analytics callbacks and no GIPHY customer identifier.

## Limits and checks

A search returns 24 results at a time, takes 50 characters and waits for a pause of 280 ms in typing. Changing the words replaces the last request. Closing the picker, leaving the channel or a window that goes out of sight cancels what is on its way. A decoder that already runs finishes; there is one at a time. The picker keeps the pictures of the tiles on view and loads the others again when they return.

A tile downloads up to 2 MiB, a GIF in a message up to 16 MiB. A short GIF is unpacked whole. One of more than 96 frames, 24 million pixels in all or 16 MiB unpacked is unpacked as it plays, a few frames ahead. Once the GIFs on view hold 32 MiB of unpacked pixels the next one stands on its first frame, and past 36 MiB it is not shown. With reduced motion the app asks for a still picture where the provider has one and otherwise shows the first frame.

Run from `desktop/`. These tests use synthetic pictures and loopback HTTP. They do not measure a real provider's delay or the GPU.

```sh
cargo test --locked -p stellarr-client -p stellarr-demo --lib gifs -- --nocapture
cargo test --locked -p stellarr-client --test wire
cargo test --locked -p stellarr-demo --lib gif_cost -- --ignored --nocapture
STELLARR_GIF_PREVIEW=1 STELLARR_PREVIEW_DIR="$TMPDIR" cargo test --locked -p stellarr-demo --lib preview_embeds -- --ignored
```
