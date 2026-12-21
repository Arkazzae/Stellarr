import { describe, expect, it } from "vitest";

import { parseEpoch } from "./encryptionParsers";

const EPOCH = {
  version: 2,
  id: "4f2a8c7e-1b3d-4e5f-8a9b-0c1d2e3f4a5b",
  sequence: 1,
  previousEpochId: null,
  createdById: "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d",
  createdAt: "2026-12-21T10:00:00Z",
  recipients: [{ keyId: "9e8d7c6b-5a49-4382-a1b0-c9d8e7f6a5b4", kind: "account", userId: "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d" }],
  envelopes: [{ recipientKeyId: "9e8d7c6b-5a49-4382-a1b0-c9d8e7f6a5b4", ephemeralPublicKey: "e", iv: "i", ciphertext: "c" }],
};

describe("parseEpoch", () => {
  it("reads an epoch bound to both account keys", () => {
    expect(parseEpoch(EPOCH, "epoch")).toMatchObject({ version: 2, id: EPOCH.id, sequence: 1 });
  });

  it("takes no other kind, nor one that does not say", () => {
    const { version: _, ...unsaid } = EPOCH;
    for (const value of [{ ...EPOCH, version: 1 }, { ...EPOCH, version: 3 }, { ...EPOCH, version: "2" }, unsaid]) {
      expect(() => parseEpoch(value, "epoch")).toThrow(expect.objectContaining({ name: "ApiError", kind: "malformed" }));
    }
  });
});
