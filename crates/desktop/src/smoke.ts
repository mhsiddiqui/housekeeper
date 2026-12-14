// The app's check of itself, for CI (`scripts/test-appimage.sh`): in the built window, call every command that only
// reads, as a person opening each view would, so a command the window is not allowed to call fails there and not in
// someone's hands (0.7.0 shipped views that all failed with "not allowed by ACL").

import {
  about,
  cachesFound,
  defaults,
  environment,
  errorMessage,
  history,
  icons,
  lastScan,
  lastUpdateCheck,
  leftoversFound,
  orphansFound,
  profiles,
  planRemoval,
  scan,
  smokeReport,
  startup,
  storage,
  tasks,
  which,
} from "./api";
import { packageKey } from "./library";

/** One read: its name, and what it calls. */
export interface SmokeCheck {
  name: string;
  run: () => Promise<unknown>;
}

/** Every command that only reads (the ones that check for updates reach the network and are left out). */
export function smokeChecks(): SmokeCheck[] {
  return [
    { name: "about", run: about },
    { name: "last_scan", run: lastScan },
    { name: "tasks", run: tasks },
    { name: "history", run: history },
    { name: "last_update_check", run: lastUpdateCheck },
    { name: "environment", run: environment },
    { name: "profiles", run: profiles },
    { name: "which", run: () => which("sh") },
    { name: "storage", run: () => storage(false) },
    { name: "startup", run: startup },
    { name: "defaults", run: defaults },
    { name: "leftovers_found", run: leftoversFound },
    { name: "caches_found", run: cachesFound },
    { name: "orphans_found", run: orphansFound },
    { name: "icons", run: () => icons([]) },
    {
      // A plan reads and changes nothing: the first installed item's removal.
      name: "scan and plan_removal",
      run: async () => {
        const found = await scan();
        const first = found.packages[0];
        if (first) await planRemoval(packageKey(first));
      },
    },
  ];
}

/** Runs every check, one after another; the failures, each as `name: why`. */
export async function runChecks(checks: SmokeCheck[]): Promise<string[]> {
  const failures: string[] = [];
  for (const check of checks) {
    try {
      await check.run();
    } catch (failure) {
      failures.push(`${check.name}: ${errorMessage(failure)}`);
    }
  }
  return failures;
}

/** Runs the checks and tells the backend how it went, which ends the app. */
export async function runSmoke(): Promise<void> {
  const checks = smokeChecks();
  const failures = await runChecks(checks);
  await smokeReport(checks.length, failures);
}
