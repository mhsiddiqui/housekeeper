import { describe, expect, it } from "vitest";
import {
  activeCount,
  describeStep,
  downloadsToInstall,
  entriesNotInTasks,
  leftoverSize,
  lineText,
  mergeTask,
  newestEntriesFirst,
  removalsToAllow,
  sentence,
  taskStateText,
  tasksShownNow,
  undoStates,
} from "./changes";
import type { HistoryEntry, Leftover, Step, Task, TaskState } from "./types";

function task(id: number, state: TaskState, queued_at = 1_700_000_000 + id): Task {
  return {
    id,
    change: "remove",
    item: `dpkg:app${id}`,
    title: `App ${id}`,
    queued_at,
    state,
    entry: null,
    history_error: null,
    installs: [],
    updates: [],
    allowed_removals: [],
    own: false,
  };
}

describe("startup-file lines in a removal review", () => {
  const line = { file: "/h/.bashrc", line: 3, text: "export NVM_DIR=$HOME/.nvm" };

  it("says what a line does with the item, or that it does more", () => {
    expect(lineText({ ...line, only: { kind: "variable", name: "NVM_DIR" } })).toBe("Sets NVM_DIR to its folder");
    expect(lineText({ ...line, only: { kind: "installer" } })).toBe("Its installer added it");
    expect(lineText(line)).toBe("Does more than point at it");
  });

  it("says why a line stays before what it does", () => {
    expect(lineText({ ...line, only: { kind: "path" }, stays: "it is part of a block" })).toBe(
      "Stays: it is part of a block",
    );
  });
});

describe("steps in words", () => {
  it("says who runs each step", () => {
    expect(describeStep({ by: "user", action: { kind: "trash", path: "/home/u/.cache/x" } })).toEqual({
      who: "You",
      text: "Move /home/u/.cache/x to the Trash",
      command: null,
    });
    expect(describeStep({ by: "helper", action: { kind: "run", argv: ["/opt/x/uninstall"] } }).who).toBe(
      "Administrator (asks for your password)",
    );
  });

  it("names the tool and the packages it removes, with its command", () => {
    const step = describeStep({
      by: "helper",
      action: { kind: "remove-packages", tool: "apt", packages: ["slack-desktop", "libfoo", "libbar"], argv: ["apt-get", "remove", "slack-desktop"] },
    });
    expect(step.text).toBe("Remove slack-desktop, libfoo and libbar with apt");
    expect(step.command).toBe("apt-get remove slack-desktop");
  });

  it("quotes arguments with spaces in the command", () => {
    const step = describeStep({ by: "user", action: { kind: "run", argv: ["/opt/My App/uninstall", "--quiet", ""] } });
    expect(step.command).toBe("'/opt/My App/uninstall' --quiet ''");
  });

  it("describes moving, writing and installing a package file", () => {
    expect(describeStep({ by: "user", action: { kind: "move", from: "/a", to: "/b" } }).text).toBe("Move /a to /b");
    expect(describeStep({ by: "user", action: { kind: "write-file", path: "/a.desktop", contents: "" } }).text).toBe(
      "Write /a.desktop",
    );
    const install = describeStep({
      by: "helper",
      action: { kind: "install-package-file", tool: "dnf", file: "/d/x.rpm", argv: ["dnf", "install", "/d/x.rpm"] },
    });
    expect(install).toEqual({
      who: "Administrator (asks for your password)",
      text: "Install /d/x.rpm with dnf",
      command: "dnf install /d/x.rpm",
    });
  });

  it("tells a line taken out from a line changed, and a file put back from one removed", () => {
    const step = (action: Step["action"]) => describeStep({ by: "user", action }).text;
    expect(step({ kind: "edit-line", path: "/h/.bashrc", line: 4, text: "export A=1" })).toBe(
      "Take line 4 out of /h/.bashrc",
    );
    expect(step({ kind: "edit-line", path: "/h/.bashrc", line: 4, text: "export A=1", with: "export A='2'" })).toBe(
      "Change line 4 of /h/.bashrc",
    );
    expect(step({ kind: "restore-file", path: "/h/.bashrc", copy: "/s/1-.bashrc", sha256: "ab" })).toBe(
      "Put back /h/.bashrc from /s/1-.bashrc",
    );
    expect(step({ kind: "restore-file", path: "/h/env.sh", sha256: "ab" })).toBe(
      "Remove /h/env.sh, which was not there before",
    );
  });
});

describe("task state in words", () => {
  const lock = "/var/lib/dpkg/lock-frontend";

  it("names the program holding the lock and its process", () => {
    expect(taskStateText({ state: "waiting", holder: { lock, pid: 4242, program: "unattended-upgr" } })).toBe(
      `Waiting for unattended-upgr (process 4242) to let go of ${lock}`,
    );
  });

  it("says what it can when the holder is partly or not known", () => {
    expect(taskStateText({ state: "waiting", holder: { lock, pid: 4242, program: null } })).toBe(
      `Waiting for process 4242 to let go of ${lock}`,
    );
    expect(taskStateText({ state: "waiting", holder: { lock, pid: null, program: "apt" } })).toBe(
      `Waiting for apt to let go of ${lock}`,
    );
    expect(taskStateText({ state: "waiting", holder: { lock, pid: null, program: null } })).toBe(
      `Waiting for another program to let go of ${lock}`,
    );
  });

  it("explains a refusal and the other states", () => {
    expect(taskStateText({ state: "refused", reason: "a newer version is installed" })).toBe(
      "Not done: changed since you reviewed it (a newer version is installed)",
    );
    expect(taskStateText({ state: "queued" })).toBe("Waiting its turn");
    expect(taskStateText({ state: "finished", outcome: "not-done" })).toBe("Not done");
  });
});

describe("activity", () => {
  it("counts the tasks not over yet for the badge", () => {
    const tasks = [
      task(1, { state: "finished", outcome: "done" }),
      task(2, { state: "running" }),
      task(3, { state: "waiting", holder: { lock: "l", pid: null, program: null } }),
      task(4, { state: "checking" }),
      task(5, { state: "queued" }),
      task(6, { state: "cancelled" }),
      task(7, { state: "refused", reason: "r" }),
    ];
    expect(activeCount(tasks)).toBe(4);
  });

  it("replaces a task's state in place and adds new tasks in order", () => {
    let tasks = [task(1, { state: "running" }), task(2, { state: "queued" })];
    tasks = mergeTask(tasks, task(1, { state: "finished", outcome: "done" }));
    tasks = mergeTask(tasks, task(3, { state: "queued" }));
    expect(tasks.map((t) => [t.id, t.state.state])).toEqual([
      [1, "finished"],
      [2, "queued"],
      [3, "queued"],
    ]);
  });

  it("keeps a newer state when an older one arrives late", () => {
    const finished = [task(1, { state: "finished", outcome: "failed" })];
    expect(mergeTask(finished, task(1, { state: "running" }))).toBe(finished);
    const running = [task(1, { state: "running" })];
    expect(mergeTask(running, task(1, { state: "queued" }))[0].state.state).toBe("running");
  });

  it("places a task learnt from an event before the list among the others by when it was queued", () => {
    let tasks = [task(3, { state: "running" })];
    for (const fetched of [task(1, { state: "cancelled" }), task(2, { state: "queued" })]) tasks = mergeTask(tasks, fetched);
    expect(tasks.map((t) => t.id)).toEqual([1, 2, 3]);
  });
});

describe("history", () => {
  const entry = (title: string, at: number, extra: Partial<HistoryEntry> = {}): HistoryEntry => ({
    at,
    change: "install",
    item: `dpkg:${title}`,
    title,
    steps: [],
    outcome: "done",
    ...extra,
  });

  it("lists the newest first, and the later of two at the same second first, each with its number", () => {
    const entries = [entry("a", 100), entry("b", 300), entry("c", 200), entry("d", 300)];
    expect(newestEntriesFirst(entries).map(({ entry, number }) => `${entry.title}${number}`)).toEqual([
      "d4",
      "b2",
      "c3",
      "a1",
    ]);
  });

  it("offers undoing a change to the environment until an undo of it went through", () => {
    const steps: HistoryEntry["steps"] = [
      {
        step: { by: "user", action: { kind: "append-text", path: "/home/ana/.bashrc", text: "x" } },
        outcome: { state: "done" },
        backup: { file: "/home/ana/.bashrc", copy: "/home/ana/.local/state/housekeeper/backups/1-.bashrc" },
      },
    ];
    const changed = entry("set EDITOR to nvim", 10, { change: "environment", item: "variable:EDITOR", steps });
    const failedUndo = { ...changed, at: 20, change: "undo" as const, undoes: 10, outcome: "failed" as const };
    const removal = entry("app", 30, { change: "remove" });
    expect(undoStates([changed, failedUndo, removal])).toEqual(["undoable", "undoable", null]);
    const undo = { ...changed, at: 40, change: "undo" as const, undoes: 10 };
    expect(undoStates([changed, undo])).toEqual(["undone", "undoable"]);
    expect(undoStates([{ ...changed, steps: [] }])).toEqual([null]);
  });
});

describe("leftover sizes", () => {
  const folder = (size_bytes: number | null, size_complete: boolean): Leftover => ({
    path: "/home/u/.cache/x",
    kind: "cache",
    size_bytes,
    size_complete,
    unseen_copies: false,
  });

  it("says at least when only part of the folder was measured", () => {
    expect(leftoverSize(folder(2_100_000, true))).toBe("2.1 MB");
    expect(leftoverSize(folder(2_100_000, false))).toBe("at least 2.1 MB");
    expect(leftoverSize(folder(null, false))).toBe("size unknown");
  });
});

describe("downloads an update leaves for their install review", () => {
  const done: TaskState = { state: "finished", outcome: "done" };
  const update: Task = {
    ...task(1, done),
    change: "update",
    item: "appimage",
    installs: [
      { file: "/home/u/Downloads/A.AppImage", replacing: "/home/u/Applications/A-1.AppImage" },
      { file: "/home/u/Downloads/B.AppImage", replacing: "/home/u/Applications/B-1.AppImage" },
    ],
  };
  const install = (state: TaskState): Task => ({ ...task(2, state), change: "install", item: "/home/u/Downloads/A.AppImage" });

  it("offers each download once the update is done, until its install is queued or done", () => {
    const files = (tasks: Task[]) => downloadsToInstall(update, tasks).map(({ after, index }) => [index, after.file]);
    expect(downloadsToInstall({ ...update, state: { state: "running" } }, [])).toEqual([]);
    expect(files([update])).toEqual([
      [0, "/home/u/Downloads/A.AppImage"],
      [1, "/home/u/Downloads/B.AppImage"],
    ]);
    expect(files([update, install({ state: "queued" })])).toEqual([[1, "/home/u/Downloads/B.AppImage"]]);
    expect(files([update, install(done)])).toEqual([[1, "/home/u/Downloads/B.AppImage"]]);
    expect(files([update, install({ state: "refused", reason: "it changed" })])).toHaveLength(2);
  });
});

describe("updates the root helper refused for removals", () => {
  const system = { by: "helper" as const, action: { kind: "upgrade-system" as const, tool: "zypper", argv: ["zypper", "dup"] } };
  const refused = (wouldRemove: string[], outcome: "failed" | "done" = "failed"): Task => ({
    ...task(1, { state: "finished", outcome }),
    change: "update",
    item: "rpm",
    updates: ["rpm:curl", "rpm:vim"],
    allowed_removals: ["libfoo"],
    entry: {
      at: 1,
      change: "update",
      item: "rpm",
      title: "RPM packages",
      steps: [{ step: system, outcome: { state: "failed", reason: "refused" }, would_remove: wouldRemove }],
      outcome,
    },
  });

  it("offers the same updates again, allowing what was allowed before and what the helper named", () => {
    const task = refused(["libcurl-mini4", "libfoo"]);
    expect(removalsToAllow(task, [task])).toEqual({
      reported: ["libcurl-mini4", "libfoo"],
      items: ["rpm:curl", "rpm:vim"],
      allowRemovals: ["libfoo", "libcurl-mini4"],
    });
  });

  it("offers nothing for an update that failed otherwise, one that is done, or one tried again", () => {
    expect(removalsToAllow(refused([]), [])).toBeNull();
    expect(removalsToAllow(refused(["libcurl-mini4"], "done"), [])).toBeNull();
    const failed = refused(["libcurl-mini4"]);
    const again: Task = { ...failed, id: 2, state: { state: "running" }, entry: null };
    expect(removalsToAllow(failed, [failed, again])).toBeNull();
  });
});

describe("a clause core words to follow a label", () => {
  it("starts with a capital and leaves what starts otherwise alone", () => {
    expect(sentence("this version is installed already")).toBe("This version is installed already");
    expect(sentence("`housekeeper env set` changes them")).toBe("`housekeeper env set` changes them");
    expect(sentence("Already a sentence")).toBe("Already a sentence");
    expect(sentence("")).toBe("");
  });

  it("words package-manager steps as commands, like the others", () => {
    expect(
      describeStep({
        by: "user",
        action: { kind: "upgrade-packages", tool: "apt", packages: [{ package: "bluez", version: "5.85" }], argv: ["apt"] },
      }).text,
    ).toBe("Update bluez with apt");
    expect(describeStep({ by: "user", action: { kind: "upgrade-system", tool: "pacman", argv: ["pacman"] } }).text).toBe(
      "Update the whole system with pacman",
    );
    expect(
      describeStep({ by: "user", action: { kind: "hold-package", tool: "apt-mark", package: "bluez", hold: false, argv: [] } })
        .text,
    ).toBe("Release bluez with apt-mark");
    expect(
      describeStep({ by: "helper", action: { kind: "clean-package-cache", tool: "apt", argv: ["apt-get", "clean"] } }),
    ).toMatchObject({ text: "Empty the cache of apt", command: "apt-get clean" });
  });
});

describe("Activity: what is shown now and what is left to the history", () => {
  const done: TaskState = { state: "finished", outcome: "done" };
  const entry = (item: string, at: number): HistoryEntry => ({
    at,
    change: "remove",
    item,
    title: item,
    steps: [],
    outcome: "done",
  });
  const finished = (id: number, state: TaskState = done): Task => ({
    ...task(id, state),
    entry: entry(`dpkg:app${id}`, 1_700_000_000 + id),
  });

  it("keeps a change that has not ended, did not run or has no entry, and lets a finished one stand as its history entry", () => {
    const tasks = [
      finished(1),
      task(2, { state: "running" }),
      task(3, { state: "queued" }),
      task(4, { state: "cancelled" }),
      task(5, { state: "refused", reason: "it changed" }),
      { ...finished(6), history_error: "disk full" },
      finished(7, { state: "finished", outcome: "failed" }),
    ];
    expect(tasksShownNow(tasks).map((t) => t.id)).toEqual([2, 3, 4, 5, 6]);
  });

  it("keeps a finished update while it still offers to install its download", () => {
    const update: Task = {
      ...finished(1),
      change: "update",
      item: "appimage",
      installs: [{ file: "/d/A.AppImage", replacing: "/a/A-1.AppImage" }],
    };
    expect(tasksShownNow([update]).map((t) => t.id)).toEqual([1]);
    const install: Task = { ...task(2, done), change: "install", item: "/d/A.AppImage" };
    expect(tasksShownNow([update, install]).map((t) => t.id)).toEqual([2]);
  });

  it("drops the history entries of the tasks it shows, and no others", () => {
    const rows = [
      { entry: entry("dpkg:app1", 1_700_000_001), number: 1 },
      { entry: entry("dpkg:app2", 1_700_000_002), number: 2 },
    ];
    expect(entriesNotInTasks(rows, [finished(1)]).map((row) => row.number)).toEqual([2]);
    expect(entriesNotInTasks(rows, [task(9, { state: "running" })]).map((row) => row.number)).toEqual([1, 2]);
  });
});
