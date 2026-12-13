import { describe, expect, it } from "vitest";
import { MAX_AGE_SECONDS, needsLoad, type KeptState } from "./kept";

const NOW = 1_700_000_000;
const kept: KeptState = { hasData: true, failed: false, at: NOW - 60, seenVersion: 3, seenAgain: 0 };

describe("when a kept result is read again", () => {
  it("is shown as it is while it is recent and nothing changed", () => {
    expect(needsLoad(kept, 3, 0, NOW)).toBe(false);
    expect(needsLoad({ ...kept, at: NOW - MAX_AGE_SECONDS }, 3, 0, NOW)).toBe(false);
  });

  it("is read again when there is none, the last read failed, or it is older than the limit", () => {
    expect(needsLoad({ ...kept, hasData: false, at: null }, 3, 0, NOW)).toBe(true);
    expect(needsLoad({ ...kept, failed: true }, 3, 0, NOW)).toBe(true);
    expect(needsLoad({ ...kept, at: NOW - MAX_AGE_SECONDS - 1 }, 3, 0, NOW)).toBe(true);
    expect(needsLoad({ ...kept, at: null }, 3, 0, NOW)).toBe(true);
  });

  it("is read again after a change ended or a refresh was asked for, however recent it is", () => {
    expect(needsLoad(kept, 4, 0, NOW)).toBe(true);
    expect(needsLoad(kept, 3, 1, NOW)).toBe(true);
  });
});
