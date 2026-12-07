import { afterEach, expect, it, vi } from "vitest";

import { request } from "@/lib/api/transport";
import type * as Transport from "@/lib/api/transport";

import { createActivityFiles } from "./sharedFiles";

vi.mock("@/lib/api/transport", async (importOriginal) => ({
  ...(await importOriginal<typeof Transport>()),
  request: vi.fn(),
}));

afterEach(() => { vi.clearAllMocks(); vi.unstubAllGlobals(); });

const lease = { install: "inst-1", access: "lease-1" };
const options = () => ({ signal: new AbortController().signal, onProgress: vi.fn() });

/** An upload that answers as the server does once the body is sent. */
function uploads(answer: { status: number; body: string; code?: string }) {
  const sent: { method?: string; url?: string; headers: Record<string, string>; body?: unknown } = { headers: {} };
  class Upload {
    status = 0;
    responseText = "";
    upload: { onprogress: ((event: { loaded: number }) => void) | null } = { onprogress: null };
    onload: (() => void) | null = null;
    onerror: (() => void) | null = null;
    onabort: (() => void) | null = null;
    open(method: string, url: string) { Object.assign(sent, { method, url }); }
    setRequestHeader(name: string, value: string) { sent.headers[name] = value; }
    getResponseHeader(name: string) { return name === "X-Stellarr-Code" ? answer.code ?? null : null; }
    abort() { this.onabort?.(); }
    send(body: unknown) {
      sent.body = body;
      this.upload.onprogress?.({ loaded: 3 });
      Object.assign(this, { status: answer.status, responseText: answer.body });
      this.onload?.();
    }
  }
  vi.stubGlobal("XMLHttpRequest", Upload);
  return sent;
}

it("sends a file's bytes with the lease and the connected frame, and hands back what the server says", async () => {
  const kept = { id: "f1", name: "a.png", type: "image/png", size: 3, author: "u1", createdAt: 1 };
  const sent = uploads({ status: 200, body: JSON.stringify(kept) });
  const files = createActivityFiles("chan-1", lease, () => "frame-1");
  const progress = options();
  const blob = new Blob(["png"]);
  expect(await files.put({ scope: "channel", blob, name: "a b.png", type: "image/png" }, progress)).toEqual(kept);
  expect(sent.method).toBe("POST");
  expect(sent.url).toBe("/api/activities/chan-1/storage/files?scope=channel&name=a+b.png&type=image%2Fpng");
  expect(sent.headers).toMatchObject({ "X-Stellarr-Install": "inst-1", "X-Stellarr-Access": "lease-1", "X-Stellarr-Frame": "frame-1",
    "X-Stellarr-Client": "web", "Content-Type": "application/octet-stream" });
  expect(sent.body).toBe(blob);
  expect(progress.onProgress).toHaveBeenCalledWith({ loaded: 3, total: 3 });
});

it("names the reason of a refused upload, and refuses before sending while no frame is connected", async () => {
  uploads({ status: 507, body: JSON.stringify({ title: "Your files in this activity would pass 64 MiB.", code: "quota" }) });
  const files = createActivityFiles("personal", lease, () => "frame-1");
  await expect(files.put({ scope: "instance", blob: new Blob(["x"]), name: "a", type: "a/b" }, options()))
    .rejects.toMatchObject({ name: "StorageError", code: "quota", message: "Your files in this activity would pass 64 MiB." });
  // The instance's own limits on stored bytes answer without a code.
  uploads({ status: 507, body: JSON.stringify({ title: "Storage is full." }) });
  await expect(files.put({ scope: "instance", blob: new Blob(["x"]), name: "a", type: "a/b" }, options()))
    .rejects.toMatchObject({ code: "quota", message: "Storage is full." });
  const sent = uploads({ status: 200, body: "{}" });
  const idle = createActivityFiles("personal", lease, () => undefined);
  await expect(idle.put({ scope: "instance", blob: new Blob(["x"]), name: "a", type: "a/b" }, options())).rejects.toMatchObject({ code: "unavailable" });
  expect(sent.url).toBeUndefined();
});

it("fetches a file's inert bytes and types the Blob as it was kept", async () => {
  vi.mocked(request).mockResolvedValueOnce(new Response("hello", {
    headers: { "Content-Type": "application/octet-stream", "Content-Length": "5", "X-Stellarr-File-Type": "text/plain" },
  }));
  const files = createActivityFiles("chan-1", lease, () => "frame-1");
  const blob = await files.get({ scope: "instance", file: "f1" }, options());
  expect([await blob.text(), blob.type]).toEqual(["hello", "text/plain"]);
  const [path, init] = vi.mocked(request).mock.calls[0]!;
  expect(path).toBe("/api/activities/chan-1/storage/file");
  expect(init.method).toBe("POST");
  expect(JSON.parse(String(init.body))).toEqual({ install: "inst-1", access: "lease-1",
    action: { call: "fileGet", scope: "instance", file: "f1", frame: "frame-1" } });
  vi.mocked(request).mockResolvedValueOnce(Response.json({ title: "No such file.", code: "notFound" }, { status: 404 }));
  await expect(files.get({ scope: "instance", file: "f2" }, options())).rejects.toMatchObject({ code: "notFound", message: "No such file." });
});
