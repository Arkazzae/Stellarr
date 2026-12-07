/** What one frame may have under way: transfers at a time and waiting, and the largest file. */
export const fileTransferLimits: { concurrent: number; queued: number; progressMs: number; fileBytes: number };
/** A file as the server describes it. */
export interface HostStoredFile { id: string; name: string; type: string; size: number; author: string | null; createdAt: number }
type Progress = (progress: { loaded: number; total: number }) => void;
/**
 * One launch's shared files, as `bindMediaHost({ files })` asks for them. A
 * rejection whose `code` is a storage code reaches the frame as it is;
 * anything else as `failed`.
 */
export interface HostFiles {
  put(file: { scope: "instance" | "channel"; blob: Blob; name: string; type: string },
    options: { signal: AbortSignal; onProgress: Progress }): Promise<HostStoredFile>;
  get(file: { scope: "instance" | "channel"; file: string }, options: { signal: AbortSignal; onProgress: Progress }): Promise<Blob>;
}
/** One frame's transfers, held to `fileTransferLimits`. */
export function createFileBridge(files: HostFiles | undefined): {
  request(data: Record<string, unknown>, send: (message: Record<string, unknown>) => void): void;
  cancel(id: number): void;
  reset(): void;
};
/** Where and how each request goes; the bytes travel as `httpFiles` sends them. */
export function httpFiles(routes: {
  put(file: { scope: string; name: string; type: string; size: number }): { url: string; headers?: Record<string, string> };
  get(file: { scope: string; file: string }): { url: string; headers?: Record<string, string>; body?: BodyInit };
  fetch?: typeof fetch;
}): HostFiles;
