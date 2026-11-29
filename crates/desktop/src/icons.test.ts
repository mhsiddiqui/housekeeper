import { describe, expect, it } from "vitest";
import { ICON_BATCH, IconStore } from "./icons";

/** A store whose flushes run only when the test says, and a record of every call the backend got. */
function setup(answer: (names: string[]) => Record<string, string> | Error) {
  const calls: string[][] = [];
  let scheduled = 0;
  const store = new IconStore(
    async (names) => {
      calls.push(names);
      const result = answer(names);
      if (result instanceof Error) throw result;
      return result;
    },
    () => {
      scheduled += 1;
    },
  );
  return { store, calls, scheduled: () => scheduled };
}

const found = (names: string[]) => Object.fromEntries(names.filter((n) => n.startsWith("ok")).map((n) => [n, `data:${n}`]));

describe("icons", () => {
  it("asks for each name once, however often it is wanted", async () => {
    const { store, calls } = setup(found);
    for (const name of ["ok-a", "missing", "ok-a", "missing"]) store.want(name);
    await store.flush();
    store.want("ok-a");
    store.want("missing");
    await store.flush();
    expect(calls).toEqual([["ok-a", "missing"]]);
    expect(store.get("ok-a")).toBe("data:ok-a");
    expect(store.get("missing")).toBeUndefined();
  });

  it("sends many names in batches of at most 512", async () => {
    const { store, calls, scheduled } = setup(found);
    const names = Array.from({ length: 1200 }, (_, i) => `ok-${i}`);
    for (const name of names) store.want(name);
    expect(scheduled()).toBe(1);
    await store.flush();
    expect(calls.map((batch) => batch.length)).toEqual([ICON_BATCH, ICON_BATCH, 1200 - 2 * ICON_BATCH]);
    expect(calls.flat()).toEqual(names);
    expect(store.get("ok-1199")).toBe("data:ok-1199");
  });

  it("asks again for names whose call failed", async () => {
    let fail = true;
    const { store, calls } = setup((names) => (fail ? new Error("backend gone") : found(names)));
    store.want("ok-a");
    await store.flush();
    fail = false;
    store.want("ok-a");
    await store.flush();
    expect(calls).toEqual([["ok-a"], ["ok-a"]]);
    expect(store.get("ok-a")).toBe("data:ok-a");
  });

  it("tells subscribers when icons arrive", async () => {
    const { store } = setup(found);
    let heard = 0;
    const stop = store.subscribe(() => (heard += 1));
    store.want("ok-a");
    await store.flush();
    stop();
    store.want("ok-b");
    await store.flush();
    expect(heard).toBe(1);
  });
});
