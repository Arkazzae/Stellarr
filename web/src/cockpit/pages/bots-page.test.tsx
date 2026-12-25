import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { FreshSecondStepDialog } from "../components/fresh-second-step-dialog";
import { t } from "../i18n";
import { BotsPage } from "./bots-page";
import { KIND_EXPLANATION, describeChange, type BotChange, type DifferenceKind } from "./bots/library";

const BASE = "/api/cockpit/bots";
const SETTINGS = "/api/cockpit/settings";

const party = { name: "Dice Club", url: "https://dice.example" };
const hosting = { name: "Dice Hosting", url: "https://hosting.example" };
const roll = {
  name: "roll",
  description: "Roll dice, for example 2d6.",
  options: [{ name: "dice", description: "Dice expression", type: "string", required: true }],
};

function bot(extra: Record<string, unknown> = {}) {
  return {
    id: "a1",
    slug: "dice",
    name: "Dice",
    description: "Roll dice in a channel.",
    author: party,
    operator: party,
    version: "1.0.0",
    enabled: true,
    paired: true,
    online: true,
    answering: true,
    installations: 3,
    commands: [roll],
    ...extra,
  };
}

function manifest(extra: Record<string, unknown> = {}) {
  return {
    protocol: 1,
    id: "dice",
    version: "1.0.0",
    name: "Dice",
    description: "Roll dice in a channel.",
    author: party,
    permissions: ["commands.respond"],
    commands: [roll],
    ...extra,
  };
}

const MANIFEST_TEXT = JSON.stringify(manifest());
const NEWER_TEXT = JSON.stringify(manifest({ version: "1.1.0" }));
const TOKEN = "credential-that-is-shown-once-0123456789";

/** The settings the grace card reads and saves back, with only the fields the call needs. */
const settings = (days = 30) => ({ instanceName: "Home", timeZone: "UTC", botRevisionGraceDays: days });

interface Sent {
  method: string;
  path: string;
  body: unknown;
}

let sent: Sent[] = [];
let answers: Record<string, () => Response> = {};

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": status >= 400 ? "application/problem+json" : "application/json" },
  });
const problem = (status: number, body: Record<string, unknown> = {}) => json({ status, title: "Refused", ...body }, status);

/** Answers each request by its method and path, and fails the test on one nobody expected. */
function serve(more: Record<string, () => Response> = {}) {
  answers = {
    [`GET ${BASE}`]: () => json({ bots: [bot()] }),
    [`GET ${SETTINGS}`]: () => json(settings()),
    ...more,
  };
}

const requests = (method: string, path: string) => sent.filter((call) => call.method === method && call.path === path);

beforeEach(() => {
  sent = [];
  serve();
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      const path = String(input);
      sent.push({ method, path, body: init?.body === undefined ? undefined : JSON.parse(String(init.body)) });
      const answer = answers[`${method} ${path}`];
      if (!answer) throw new Error(`Unexpected request ${method} ${path}`);
      return answer();
    }),
  );
});

afterEach(() => {
  vi.unstubAllGlobals();
});

async function openMenu(user: ReturnType<typeof userEvent.setup>, item: string, name = "Dice") {
  await user.click(await screen.findByRole("button", { name: t("bots.actions", { name }) }));
  await user.click(screen.getByRole("menuitem", { name: item }));
  return screen.getByRole("dialog");
}

function paste(text: string) {
  fireEvent.change(screen.getByLabelText(t("bots.paste")), { target: { value: text } });
}

describe("BotsPage: the list", () => {
  it("lists each bot with its version, author, operator, state, connection and the installations it has", async () => {
    serve({
      [`GET ${BASE}`]: () =>
        json({
          bots: [
            bot(),
            bot({
              id: "a2",
              slug: "quiz",
              name: "Quiz",
              operator: hosting,
              enabled: false,
              paired: false,
              online: false,
              answering: false,
              installations: 0,
              version: "2.1.0",
            }),
          ],
        }),
    });
    render(<BotsPage />);

    const dice = (await screen.findByText("Dice")).closest("tr")!;
    expect(within(dice).getByText("dice")).toBeTruthy();
    expect(within(dice).getByText("1.0.0")).toBeTruthy();
    expect(within(dice).getAllByText("Dice Club")).toHaveLength(2);
    expect(within(dice).getByText("https://dice.example")).toBeTruthy();
    expect(within(dice).getByRole("switch").getAttribute("aria-checked")).toBe("true");
    expect(within(dice).getByText(t("bots.paired"))).toBeTruthy();
    expect(within(dice).getByText(t("bots.online"))).toBeTruthy();
    expect(within(dice).getByText(t("bots.answering"))).toBeTruthy();
    expect(within(dice).getByText("3")).toBeTruthy();

    const quiz = screen.getByText("Quiz").closest("tr")!;
    expect(within(quiz).getByText("Dice Hosting")).toBeTruthy();
    expect(within(quiz).getByRole("switch").getAttribute("aria-checked")).toBe("false");
    expect(within(quiz).getByText(t("bots.notPaired"))).toBeTruthy();
    expect(within(quiz).getByText(t("bots.offline"))).toBeTruthy();
    expect(within(quiz).getByText(t("bots.notAnswering"))).toBeTruthy();
  });

  it("says no bot has been admitted when the catalog is empty", async () => {
    serve({ [`GET ${BASE}`]: () => json({ bots: [] }) });
    render(<BotsPage />);

    expect(await screen.findByText(t("bots.empty"))).toBeTruthy();
  });

  it("says the catalog could not be read", async () => {
    serve({ [`GET ${BASE}`]: () => problem(500, { detail: "The database is busy." }) });
    render(<BotsPage />);

    expect(await screen.findByText("The database is busy.")).toBeTruthy();
  });

  it("says an answer it cannot read is one", async () => {
    serve({ [`GET ${BASE}`]: () => json({ bots: [{ id: "a1" }] }) });
    render(<BotsPage />);

    expect(await screen.findByText(t("bots.malformed"))).toBeTruthy();
  });
});

describe("BotsPage: admitting a bot", () => {
  async function toReview(user: ReturnType<typeof userEvent.setup>, review: Record<string, unknown> = {}) {
    serve({
      [`POST ${BASE}/review`]: () => json({ manifest: manifest(), digest: "d1", existing: null, ...review }),
    });
    render(<BotsPage />);
    await user.click(await screen.findByRole("button", { name: t("bots.admit") }));
    paste(MANIFEST_TEXT);
    await user.click(screen.getByRole("button", { name: t("bots.review") }));
    await screen.findByText(t("bots.admit.review"));
  }

  it("reads a file the owner chose into the field, and sends the manifest to be reviewed", async () => {
    const user = userEvent.setup();
    serve({ [`POST ${BASE}/review`]: () => json({ manifest: manifest(), digest: "d1", existing: null }) });
    render(<BotsPage />);
    await user.click(await screen.findByRole("button", { name: t("bots.admit") }));

    const file = new File([MANIFEST_TEXT], "stellarr.bot.json", { type: "application/json" });
    await user.upload(screen.getByLabelText(t("bots.file")), file);
    await waitFor(() => expect((screen.getByLabelText(t("bots.paste")) as HTMLTextAreaElement).value).toBe(MANIFEST_TEXT));
    await user.click(screen.getByRole("button", { name: t("bots.review") }));

    await screen.findByText(t("bots.admit.review"));
    expect(requests("POST", `${BASE}/review`)[0]?.body).toEqual({ manifest: MANIFEST_TEXT });
  });

  it("shows the parsed manifest: its author, commands with their options, and permissions", async () => {
    const user = userEvent.setup();
    await toReview(user);

    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getAllByText("dice")).toHaveLength(2);
    expect(within(dialog).getByText("Dice Club")).toBeTruthy();
    expect(within(dialog).getByRole("link", { name: "https://dice.example" }).getAttribute("href")).toBe(
      "https://dice.example",
    );
    expect(within(dialog).getByText(t("bots.permission.respond"))).toBeTruthy();
    const commands = within(dialog).getByRole("list", { name: t("bots.commands") });
    expect(within(commands).getByText("roll")).toBeTruthy();
    expect(within(commands).getByText("Roll dice, for example 2d6.")).toBeTruthy();
    expect(within(commands).getByText("dice")).toBeTruthy();
    expect(within(commands).getByText("Dice expression")).toBeTruthy();
    // Nothing is stored until the owner admits it.
    expect(requests("POST", BASE)).toHaveLength(0);
  });

  it("says of a bot that posts on its own what approving that allows, and that it has no commands", async () => {
    const user = userEvent.setup();
    await toReview(user, { manifest: manifest({ permissions: ["messages.send"], commands: [] }) });

    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getByText(t("bots.permission.send"))).toBeTruthy();
    expect(within(dialog).getByText(t("bots.permission.sendMore"))).toBeTruthy();
    expect(within(dialog).queryByText(t("bots.permission.respond"))).toBeNull();
    expect(within(dialog).queryByRole("list", { name: t("bots.commands") })).toBeNull();
    expect(within(dialog).getByText(t("bots.none"))).toBeTruthy();
  });

  it("offers the operator prefilled from the author, with the reason they may differ", async () => {
    const user = userEvent.setup();
    await toReview(user);

    expect((screen.getByLabelText(t("bots.operator.name")) as HTMLInputElement).value).toBe("Dice Club");
    expect((screen.getByLabelText(t("bots.operator.url")) as HTMLInputElement).value).toBe("https://dice.example");
    expect(screen.getByText(t("bots.operator.why"))).toBeTruthy();
  });

  it("admits with the operator as edited, and shows the credential once, with copy and the plain statement", async () => {
    const user = userEvent.setup();
    const writeText = vi.fn(async () => {});
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    await toReview(user);
    serve({
      ...answers,
      [`POST ${BASE}`]: () => json({ bot: bot(), token: TOKEN }, 201),
    });

    const name = screen.getByLabelText(t("bots.operator.name"));
    await user.clear(name);
    await user.type(name, "Dice Hosting");
    const url = screen.getByLabelText(t("bots.operator.url"));
    await user.clear(url);
    await user.type(url, "https://hosting.example");
    await user.click(screen.getByRole("button", { name: t("bots.admit.confirm") }));

    const credential = await screen.findByLabelText(t("bots.credential.label"));
    expect((credential as HTMLInputElement).value).toBe(TOKEN);
    expect(requests("POST", BASE)[0]?.body).toEqual({ manifest: MANIFEST_TEXT, operator: hosting });
    expect(screen.getByText(t("bots.credential.once"))).toBeTruthy();
    expect(screen.getByText(t("bots.credential.private"))).toBeTruthy();

    await user.click(screen.getByRole("button", { name: t("bots.credential.copy") }));
    expect(writeText).toHaveBeenCalledExactlyOnceWith(TOKEN);
    expect(await screen.findByRole("button", { name: t("bots.credential.copied") })).toBeTruthy();
    // The list is read again, so the new bot is in it.
    await waitFor(() => expect(requests("GET", BASE).length).toBeGreaterThanOrEqual(2));
  });

  it("drops the credential when the dialog closes: it is in no page and no field afterwards", async () => {
    const user = userEvent.setup();
    await toReview(user);
    serve({ ...answers, [`POST ${BASE}`]: () => json({ bot: bot(), token: TOKEN }, 201) });
    await user.click(screen.getByRole("button", { name: t("bots.admit.confirm") }));
    await screen.findByLabelText(t("bots.credential.label"));
    expect(document.body.innerHTML).toContain(TOKEN);

    await user.click(screen.getByRole("button", { name: t("bots.credential.done") }));

    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(document.body.innerHTML).not.toContain(TOKEN);
    expect(screen.queryByDisplayValue(TOKEN)).toBeNull();

    // Opening the dialog again starts from nothing.
    await user.click(screen.getByRole("button", { name: t("bots.admit") }));
    expect(document.body.innerHTML).not.toContain(TOKEN);
  });

  it("says so when the same file was admitted before, and shows no credential", async () => {
    const user = userEvent.setup();
    await toReview(user);
    serve({ ...answers, [`POST ${BASE}`]: () => json({ bot: bot(), token: null }) });

    await user.click(screen.getByRole("button", { name: t("bots.admit.confirm") }));

    expect(await screen.findByText(t("bots.admit.already", { name: "Dice" }))).toBeTruthy();
    expect(screen.queryByLabelText(t("bots.credential.label"))).toBeNull();
  });

  it("does not offer to admit a bot whose id is in the catalog, and points to Update", async () => {
    const user = userEvent.setup();
    await toReview(user, { existing: { id: "a1", version: "1.0.0", difference: { kind: "display", changes: [] } } });

    expect(screen.getByText(t("bots.admit.exists", { version: "1.0.0" }))).toBeTruthy();
    expect((screen.getByRole("button", { name: t("bots.admit.confirm") }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("says bot-exists when the slug was taken by another file in the meantime", async () => {
    const user = userEvent.setup();
    await toReview(user);
    serve({ ...answers, [`POST ${BASE}`]: () => problem(409, { code: "bot-exists" }) });

    await user.click(screen.getByRole("button", { name: t("bots.admit.confirm") }));

    expect(await screen.findByText(t("bots.err.exists"))).toBeTruthy();
    expect(screen.queryByLabelText(t("bots.credential.label"))).toBeNull();
  });

  it("shows a manifest fault as the server worded it, under a heading of the panel's", async () => {
    const user = userEvent.setup();
    serve({
      [`POST ${BASE}/review`]: () =>
        problem(400, { errors: { manifest: ["commands[0].name: must match ^[a-z][a-z0-9-]{0,31}$"] } }),
    });
    render(<BotsPage />);
    await user.click(await screen.findByRole("button", { name: t("bots.admit") }));
    paste("{}");

    await user.click(screen.getByRole("button", { name: t("bots.review") }));

    expect(await screen.findByText(t("bots.err.manifest"))).toBeTruthy();
    expect(screen.getByText("commands[0].name: must match ^[a-z][a-z0-9-]{0,31}$")).toBeTruthy();
  });

  it("shows the server's sentence under the operator field it refused", async () => {
    const user = userEvent.setup();
    await toReview(user);
    serve({
      ...answers,
      [`POST ${BASE}`]: () => problem(400, { errors: { "operator.url": ["The address has to be an https link."] } }),
    });

    await user.click(screen.getByRole("button", { name: t("bots.admit.confirm") }));

    const alerts = await screen.findAllByText("The address has to be an https link.");
    expect(alerts.length).toBeGreaterThanOrEqual(1);
    expect(screen.getByLabelText(t("bots.operator.url")).getAttribute("aria-invalid")).toBe("true");
  });

  it("goes back from the review to the file, keeping its text", async () => {
    const user = userEvent.setup();
    await toReview(user);

    await user.click(screen.getByRole("button", { name: t("bots.back") }));

    expect((screen.getByLabelText(t("bots.paste")) as HTMLTextAreaElement).value).toBe(MANIFEST_TEXT);
  });
});

describe("BotsPage: updating a bot", () => {
  const reviewed = (kind: DifferenceKind, changes: BotChange[], extra: Record<string, unknown> = {}) => ({
    [`POST ${BASE}/review`]: () =>
      json({
        manifest: manifest({ version: "1.1.0" }),
        digest: "d2",
        existing: { id: "a1", version: "1.0.0", difference: { kind, changes }, ...extra },
      }),
  });

  async function toReview(user: ReturnType<typeof userEvent.setup>) {
    render(<BotsPage />);
    await openMenu(user, t("bots.update"));
    paste(NEWER_TEXT);
    await user.click(screen.getByRole("button", { name: t("bots.review") }));
    await screen.findByText(t("bots.update.review", { name: "Dice" }));
  }

  it.each([
    ["display", [{ what: "name", command: null, option: null, permission: null }]],
    ["removal", [{ what: "command.removed", command: "roll", option: null, permission: null }]],
    ["consent", [{ what: "command.added", command: "coin", option: null, permission: null }]],
  ] as const)("explains an update of kind %s, lists its differences and says the order of release", async (kind, changes) => {
    const user = userEvent.setup();
    serve(reviewed(kind, [...changes]));
    await toReview(user);

    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getByText(t(KIND_EXPLANATION[kind]))).toBeTruthy();
    const list = within(dialog).getByRole("list", { name: t("bots.update.differences") });
    expect(within(list).getByText(describeChange(changes[0], "dice"))).toBeTruthy();
    expect(within(dialog).getByText("1.0.0 → 1.1.0")).toBeTruthy();
    // Deploy a worker that handles the new revision before approving it.
    expect(within(dialog).getByText(t("bots.update.order"))).toBeTruthy();
    expect(requests("POST", `${BASE}/a1/revisions`)).toHaveLength(0);
  });

  it("says so when nothing differs", async () => {
    const user = userEvent.setup();
    serve(reviewed("display", []));
    await toReview(user);

    expect(screen.getByText(t("bots.update.noDifferences"))).toBeTruthy();
  });

  it("approves the manifest that was reviewed and says how many installations moved and how many wait", async () => {
    const user = userEvent.setup();
    serve({
      ...reviewed("consent", [{ what: "command.added", command: "coin", option: null, permission: null }]),
      [`POST ${BASE}/a1/revisions`]: () => json({ bot: bot({ version: "1.1.0" }), moved: 3, pinned: 2 }),
    });
    await toReview(user);

    await user.click(screen.getByRole("button", { name: t("bots.update.approve", { version: "1.1.0" }) }));

    expect(await screen.findByText(t("bots.update.result", { moved: 3, pinned: 2 }))).toBeTruthy();
    expect(requests("POST", `${BASE}/a1/revisions`)[0]?.body).toEqual({ manifest: NEWER_TEXT });
    await waitFor(() => expect(requests("GET", BASE).length).toBeGreaterThanOrEqual(2));
    await user.click(screen.getByRole("button", { name: t("bots.credential.done") }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(screen.getByText(t("bots.updated", { name: "Dice", version: "1.1.0" }))).toBeTruthy();
  });

  it("refuses a file that is for another bot before anything is approved", async () => {
    const user = userEvent.setup();
    serve(reviewed("display", [], { id: "a-other" }));
    render(<BotsPage />);
    await openMenu(user, t("bots.update"));
    paste(NEWER_TEXT);

    await user.click(screen.getByRole("button", { name: t("bots.review") }));

    expect(await screen.findByText(t("bots.err.slugMismatch"))).toBeTruthy();
    expect(screen.queryByText(t("bots.update.review", { name: "Dice" }))).toBeNull();
  });

  it("refuses a file for a bot that is not in the catalog", async () => {
    const user = userEvent.setup();
    serve({ [`POST ${BASE}/review`]: () => json({ manifest: manifest({ id: "other" }), digest: "d", existing: null }) });
    render(<BotsPage />);
    await openMenu(user, t("bots.update"));
    paste(NEWER_TEXT);

    await user.click(screen.getByRole("button", { name: t("bots.review") }));

    expect(await screen.findByText(t("bots.err.slugMismatch"))).toBeTruthy();
  });

  it.each([
    ["bot-slug-mismatch", "bots.err.slugMismatch"],
    ["bot-digest-mismatch", "bots.err.digestMismatch"],
    ["bot-version-not-higher", "bots.err.versionNotHigher"],
  ] as const)("says %s when the approval is refused with it", async (code, key) => {
    const user = userEvent.setup();
    serve({
      ...reviewed("display", []),
      [`POST ${BASE}/a1/revisions`]: () => problem(409, { code }),
    });
    await toReview(user);

    await user.click(screen.getByRole("button", { name: t("bots.update.approve", { version: "1.1.0" }) }));

    expect(await screen.findByText(t(key))).toBeTruthy();
    expect(screen.queryByText(t("bots.update.result", { moved: 0, pinned: 0 }))).toBeNull();
  });

  it("shows a manifest fault of the update as the server worded it", async () => {
    const user = userEvent.setup();
    serve({ [`POST ${BASE}/review`]: () => problem(400, { errors: { manifest: ["version: must be a SemVer version"] } }) });
    render(<BotsPage />);
    await openMenu(user, t("bots.update"));
    paste("{}");

    await user.click(screen.getByRole("button", { name: t("bots.review") }));

    expect(await screen.findByText("version: must be a SemVer version")).toBeTruthy();
    expect(screen.getByText(t("bots.err.manifest"))).toBeTruthy();
  });
});

describe("BotsPage: changing the operator", () => {
  it("states how many installations the edit suspends, and that the credential is replaced, before it saves", async () => {
    const user = userEvent.setup();
    render(<BotsPage />);

    const dialog = await openMenu(user, t("bots.editOperator"));

    expect(within(dialog).getByText(t("bots.operator.suspends", { count: 3 }))).toBeTruthy();
    expect(within(dialog).getByText(t("bots.operator.rotates"))).toBeTruthy();
    expect(requests("PATCH", `${BASE}/a1`)).toHaveLength(0);
    // Nothing to save until the operator differs from the recorded one.
    expect((within(dialog).getByRole("button", { name: t("bots.operator.save") }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("saves the new operator and shows the new credential once", async () => {
    const user = userEvent.setup();
    serve({ [`PATCH ${BASE}/a1`]: () => json({ bot: bot({ operator: hosting }), token: TOKEN }) });
    render(<BotsPage />);
    const dialog = await openMenu(user, t("bots.editOperator"));

    const name = within(dialog).getByLabelText(t("bots.operator.name"));
    await user.clear(name);
    await user.type(name, "Dice Hosting");
    const url = within(dialog).getByLabelText(t("bots.operator.url"));
    await user.clear(url);
    await user.type(url, "https://hosting.example");
    await user.click(within(dialog).getByRole("button", { name: t("bots.operator.save") }));

    const credential = await screen.findByLabelText(t("bots.credential.label"));
    expect((credential as HTMLInputElement).value).toBe(TOKEN);
    expect(requests("PATCH", `${BASE}/a1`)[0]?.body).toEqual({ operator: hosting });
    expect(screen.getByText(t("bots.credential.replaced"))).toBeTruthy();

    await user.click(screen.getByRole("button", { name: t("bots.credential.done") }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(document.body.innerHTML).not.toContain(TOKEN);
  });

  it("shows what the server said of the field it refused", async () => {
    const user = userEvent.setup();
    serve({ [`PATCH ${BASE}/a1`]: () => problem(400, { errors: { "operator.name": ["Give the operator a name."] } }) });
    render(<BotsPage />);
    const dialog = await openMenu(user, t("bots.editOperator"));

    const name = within(dialog).getByLabelText(t("bots.operator.name"));
    await user.clear(name);
    await user.type(name, "x");
    await user.click(within(dialog).getByRole("button", { name: t("bots.operator.save") }));

    expect((await within(dialog).findAllByText("Give the operator a name.")).length).toBeGreaterThanOrEqual(1);
    expect(screen.queryByLabelText(t("bots.credential.label"))).toBeNull();
  });
});

describe("BotsPage: the credential, the switch and removing", () => {
  it("replaces the credential after a question, and shows the new one once", async () => {
    const user = userEvent.setup();
    serve({ [`POST ${BASE}/a1/credential`]: () => json({ token: TOKEN }) });
    render(<BotsPage />);
    const dialog = await openMenu(user, t("bots.rotate"));

    expect(within(dialog).getByText(t("bots.rotate.description"))).toBeTruthy();
    expect(requests("POST", `${BASE}/a1/credential`)).toHaveLength(0);
    await user.click(within(dialog).getByRole("button", { name: t("bots.rotate") }));

    expect(((await screen.findByLabelText(t("bots.credential.label"))) as HTMLInputElement).value).toBe(TOKEN);
    expect(screen.getByText(t("bots.credential.replaced"))).toBeTruthy();
    await user.click(screen.getByRole("button", { name: t("bots.credential.done") }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(document.body.innerHTML).not.toContain(TOKEN);
  });

  it("does not replace the credential when the question is cancelled", async () => {
    const user = userEvent.setup();
    render(<BotsPage />);
    const dialog = await openMenu(user, t("bots.rotate"));

    await user.click(within(dialog).getByRole("button", { name: t("bots.cancel") }));

    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(requests("POST", `${BASE}/a1/credential`)).toHaveLength(0);
  });

  it("disables a bot with the switch, and the list shows it", async () => {
    const user = userEvent.setup();
    let enabled = true;
    serve({
      [`GET ${BASE}`]: () => json({ bots: [bot({ enabled })] }),
      [`PATCH ${BASE}/a1`]: () => {
        enabled = false;
        return json({ bot: bot({ enabled }), token: null });
      },
    });
    render(<BotsPage />);

    await user.click(await screen.findByRole("switch", { name: t("bots.toggle", { name: "Dice" }) }));

    expect(requests("PATCH", `${BASE}/a1`)[0]?.body).toEqual({ enabled: false });
    await waitFor(() => expect(screen.getByRole("switch").getAttribute("aria-checked")).toBe("false"));
    expect(screen.getByText(t("bots.disabled"))).toBeTruthy();
  });

  it("enables a bot that was disabled", async () => {
    const user = userEvent.setup();
    let enabled = false;
    serve({
      [`GET ${BASE}`]: () => json({ bots: [bot({ enabled })] }),
      [`PATCH ${BASE}/a1`]: () => {
        enabled = true;
        return json({ bot: bot({ enabled }), token: null });
      },
    });
    render(<BotsPage />);

    await user.click(await screen.findByRole("switch"));

    expect(requests("PATCH", `${BASE}/a1`)[0]?.body).toEqual({ enabled: true });
    await waitFor(() => expect(screen.getByRole("switch").getAttribute("aria-checked")).toBe("true"));
  });

  it("says what went wrong when the switch is refused, and leaves the bot as it was", async () => {
    const user = userEvent.setup();
    serve({ [`PATCH ${BASE}/a1`]: () => problem(500, { detail: "The database is busy." }) });
    render(<BotsPage />);

    await user.click(await screen.findByRole("switch"));

    expect(await screen.findByText("The database is busy.")).toBeTruthy();
    expect(screen.getByRole("switch").getAttribute("aria-checked")).toBe("true");
  });

  it("removes a bot after a question that names the installations it retires", async () => {
    const user = userEvent.setup();
    let removed = false;
    serve({
      [`GET ${BASE}`]: () => json({ bots: removed ? [] : [bot()] }),
      [`DELETE ${BASE}/a1`]: () => {
        removed = true;
        return new Response(null, { status: 204 });
      },
    });
    render(<BotsPage />);
    const dialog = await openMenu(user, t("bots.remove"));

    expect(within(dialog).getByText(t("bots.remove.description", { count: 3 }))).toBeTruthy();
    expect(requests("DELETE", `${BASE}/a1`)).toHaveLength(0);
    await user.click(within(dialog).getByRole("button", { name: t("bots.remove") }));

    await waitFor(() => expect(requests("DELETE", `${BASE}/a1`)).toHaveLength(1));
    expect(await screen.findByText(t("bots.empty"))).toBeTruthy();
    expect(screen.getByText(t("bots.removed", { name: "Dice" }))).toBeTruthy();
  });

  it("keeps the bot when the removal is cancelled", async () => {
    const user = userEvent.setup();
    render(<BotsPage />);
    const dialog = await openMenu(user, t("bots.remove"));

    await user.click(within(dialog).getByRole("button", { name: t("bots.cancel") }));

    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(requests("DELETE", `${BASE}/a1`)).toHaveLength(0);
  });
});

describe("BotsPage: the days a superseded revision stays supported", () => {
  const field = () => screen.findByLabelText(t("bots.grace.label")) as Promise<HTMLInputElement>;

  it("shows the setting as it is stored", async () => {
    serve({ [`GET ${SETTINGS}`]: () => json(settings(45)) });
    render(<BotsPage />);

    expect((await field()).value).toBe("45");
    expect(screen.getByText(t("bots.grace.range", { min: 1, max: 365 }))).toBeTruthy();
  });

  it("saves a new number of days through the settings, with only that setting changed", async () => {
    const user = userEvent.setup();
    serve({ [`PUT ${SETTINGS}`]: () => json(settings(60)) });
    render(<BotsPage />);

    const input = await field();
    await waitFor(() => expect(input.value).toBe("30"));
    await user.clear(input);
    await user.type(input, "60");
    await user.click(screen.getByRole("button", { name: t("bots.grace.save") }));

    expect(await screen.findByText(t("bots.grace.saved"))).toBeTruthy();
    expect(requests("PUT", SETTINGS)[0]?.body).toMatchObject({ botRevisionGraceDays: 60, instanceName: "Home" });
    expect(input.value).toBe("60");
  });

  it.each(["0", "366", "2.5", ""])("does not offer to save %j, which is outside 1 to 365 whole days", async (value) => {
    const user = userEvent.setup();
    render(<BotsPage />);
    const input = await field();
    await waitFor(() => expect(input.value).toBe("30"));

    await user.clear(input);
    if (value !== "") await user.type(input, value);

    expect((screen.getByRole("button", { name: t("bots.grace.save") }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("shows the server's sentence when it refuses the number", async () => {
    const user = userEvent.setup();
    serve({ [`PUT ${SETTINGS}`]: () => problem(400, { errors: { botRevisionGraceDays: ["Choose 1 to 365 days."] } }) });
    render(<BotsPage />);
    const input = await field();
    await waitFor(() => expect(input.value).toBe("30"));

    await user.clear(input);
    await user.type(input, "31");
    await user.click(screen.getByRole("button", { name: t("bots.grace.save") }));

    expect(await screen.findByText("Choose 1 to 365 days.")).toBeTruthy();
  });
});

describe("BotsPage: a changing action without a fresh second step", () => {
  function renderWithDialog() {
    render(
      <>
        <BotsPage />
        <FreshSecondStepDialog />
      </>,
    );
  }

  it("opens the dialog that leads to confirming it when the switch is refused for it", async () => {
    const user = userEvent.setup();
    serve({ [`PATCH ${BASE}/a1`]: () => problem(403, { code: "fresh-mfa-required" }) });
    renderWithDialog();

    await user.click(await screen.findByRole("switch"));

    expect(await screen.findByText(t("fresh.title"))).toBeTruthy();
    expect(screen.getByRole("link", { name: t("gate.mfa.confirm") })).toBeTruthy();
  });

  it("opens it when admitting is refused for it, and says so in the dialog of the step too", async () => {
    const user = userEvent.setup();
    serve({
      [`POST ${BASE}/review`]: () => json({ manifest: manifest(), digest: "d1", existing: null }),
      [`POST ${BASE}`]: () => problem(403, { code: "fresh-mfa-required" }),
    });
    renderWithDialog();
    await user.click(await screen.findByRole("button", { name: t("bots.admit") }));
    paste(MANIFEST_TEXT);
    await user.click(screen.getByRole("button", { name: t("bots.review") }));
    await user.click(await screen.findByRole("button", { name: t("bots.admit.confirm") }));

    expect(await screen.findByText(t("fresh.title"))).toBeTruthy();
    expect(screen.getAllByText(t("bots.err.fresh")).length).toBeGreaterThanOrEqual(1);
    expect(screen.queryByLabelText(t("bots.credential.label"))).toBeNull();
  });

  it.each([
    ["rotating", "bots.rotate", `POST ${BASE}/a1/credential`],
    ["removing", "bots.remove", `DELETE ${BASE}/a1`],
  ] as const)("opens it when %s is refused for it", async (_name, item, key) => {
    const user = userEvent.setup();
    serve({ [key]: () => problem(403, { code: "fresh-mfa-required" }) });
    renderWithDialog();
    const dialog = await openMenu(user, t(item));

    await user.click(within(dialog).getByRole("button", { name: t(item) }));

    expect(await screen.findByText(t("fresh.title"))).toBeTruthy();
  });

  it("stays closed for a refusal that is not about the second step", async () => {
    const user = userEvent.setup();
    serve({ [`PATCH ${BASE}/a1`]: () => problem(403, { code: "cockpit-mfa-required" }) });
    renderWithDialog();

    await user.click(await screen.findByRole("switch"));

    await waitFor(() => expect(requests("PATCH", `${BASE}/a1`)).toHaveLength(1));
    expect(screen.queryByText(t("fresh.title"))).toBeNull();
  });
});
