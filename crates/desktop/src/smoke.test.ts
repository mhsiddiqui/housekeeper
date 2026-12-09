import { describe, expect, it } from "vitest";
import { runChecks } from "./smoke";

describe("the self-check", () => {
  it("runs every check, however many fail, and names each failure with its reason", async () => {
    const ran: string[] = [];
    const check = (name: string, fail?: unknown) => ({
      name,
      run: async () => {
        ran.push(name);
        if (fail !== undefined) throw fail;
      },
    });
    const failures = await runChecks([
      check("a"),
      check("storage", "Command storage not allowed by ACL"),
      check("b"),
      check("c", new Error("boom")),
    ]);
    expect(ran).toEqual(["a", "storage", "b", "c"]);
    expect(failures).toEqual(["storage: Command storage not allowed by ACL", "c: boom"]);
  });
});
