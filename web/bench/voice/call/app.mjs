// What a bench needs to take a person through the app: the API with the web
// client's headers, an account on the instance, the voice channel, and the
// account's saved voice settings. Shared by call.mjs and ../join/join.mjs.
import { spawnSync } from "node:child_process";

import { sleep } from "../../cdp.mjs";

export const PASSWORD = "Voice-Call-Check-1";

/**
 * The code the API logged at the container's last start, which the first
 * account founds the instance with. Every start draws a new one, so the last
 * line counts.
 */
export function setupCode(container) {
  if (process.env.STELLARR_SETUP_CODE) return process.env.STELLARR_SETUP_CODE;
  const logs = spawnSync("docker", ["logs", container], { encoding: "utf8" });
  const codes = [...`${logs.stdout ?? ""}${logs.stderr ?? ""}`.matchAll(/Setup code: ([A-Z0-9-]+)\./g)];
  const code = codes.at(-1)?.[1];
  if (code === undefined) {
    throw new Error(`No setup code in the log of ${container}; pass --container, or set STELLARR_SETUP_CODE`);
  }
  return code;
}

export const api = (page, method, path, body) =>
  page.eval(`(async () => {
    const headers = { Accept: "application/json", "X-Stellarr-Client": "web", "X-Stellarr-Client-Version": "2.0.0" };
    const server = sessionStorage.getItem("stellarr.active-server");
    if (server) headers["X-Stellarr-Server"] = server;
    const init = { method: ${JSON.stringify(method)}, headers, credentials: "same-origin" };
    ${body === undefined ? "" : `headers["Content-Type"] = "application/json"; init.body = ${JSON.stringify(JSON.stringify(body))};`}
    const response = await fetch(${JSON.stringify(path)}, init);
    return { status: response.status, body: await response.text() };
  })()`);

/**
 * Signs `person` in, or registers them: with `inviteCode`, or as the founder
 * with the setup code from `container`. Leaves the page on the app's home.
 */
export async function signIn(page, origin, person, { inviteCode, container } = {}) {
  const { username, display } = person;
  let response = await api(page, "POST", "/api/auth/login", { username, password: PASSWORD });
  if (response.status >= 400) {
    response = await api(page, "POST", "/api/auth/register", {
      username,
      displayName: display,
      email: `${username}@example.test`,
      password: PASSWORD,
      ...(inviteCode
        ? { inviteCode }
        : {
            setupCode: setupCode(container),
            initialServer: { name: "Check", description: "", textChannelName: "general", voiceChannelName: "lounge" },
          }),
    });
  }
  if (response.status >= 400) throw new Error(`${username}: sign-in failed ${response.status} ${response.body}`);
  await page.goto(`${origin}/`);
  await page.waitFor(`!!document.querySelector("textarea[aria-label^=Message]")`, 30_000);
  await sleep(800);
}

/** An invite to the founder's server, as the code another person registers with. */
export async function inviteCode(page) {
  const invite = await api(page, "POST", "/api/admin/invites");
  return JSON.parse(invite.body).url?.split("/").pop();
}

export const voiceSettings = (page) =>
  page.eval(`(() => {
    const key = Object.keys(localStorage).find((k) => k.startsWith("stellarr.voice.settings.user."));
    return key ? JSON.parse(localStorage.getItem(key)) : "defaults (nothing stored)";
  })()`);

/**
 * Saves `changes` over the account's voice settings and reloads the app until
 * it has them: the saved settings are applied again on every sign-in. The app
 * keeps a local copy only of settings that differ from its defaults, so no
 * copy at all, a few seconds after the app is up, means the defaults.
 */
export async function saveVoiceSettings(page, origin, changes) {
  const saved = await api(page, "GET", "/api/me/settings");
  if (saved.status !== 200) throw new Error(`reading voice settings returned ${saved.status}`);
  const response = await api(page, "PUT", "/api/me/settings/voice", {
    ...JSON.parse(saved.body).voice,
    version: 1,
    ...changes,
  });
  if (response.status !== 204) throw new Error(`saving voice settings returned ${response.status}`);
  await page.goto(origin + "/");
  await page.waitFor('document.querySelector("button.channel-main")');
  const applied = `(() => {
    const key = Object.keys(localStorage).find((k) => k.startsWith("stellarr.voice.settings.user."));
    if (key === undefined) return "none";
    const stored = JSON.parse(localStorage.getItem(key));
    const wanted = ${JSON.stringify(changes)};
    return Object.keys(wanted).every((name) => JSON.stringify(stored[name]) === JSON.stringify(wanted[name])) ? "yes" : "no";
  })()`;
  const until = Date.now() + 15_000;
  const noneUntil = Date.now() + 3000;
  for (;;) {
    const state = await page.eval(applied);
    if (state === "yes" || (state === "none" && Date.now() > noneUntil)) return;
    if (Date.now() > until) throw new Error(`the app did not take the saved voice settings ${JSON.stringify(changes)}`);
    await sleep(250);
  }
}

/** Clicks the voice channel "lounge". False when the rail has none. */
/** Hangs up from the voice channel with the dock's button. */
export const leaveVoice = (page) =>
  page.eval(`(() => {
    const button = document.querySelector("button.dock-hang");
    button?.click();
    return Boolean(button);
  })()`);

export const joinLounge = (page) =>
  page.eval(`(() => {
    const button = [...document.querySelectorAll("button.channel-main")]
      .find((b) => b.querySelector(".name")?.innerText.trim() === "lounge");
    button?.click();
    return Boolean(button);
  })()`);
