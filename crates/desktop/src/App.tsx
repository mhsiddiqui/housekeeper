import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { Activity } from "./Activity";
import { Cleanup, type CleanupTarget } from "./Cleanup";
import { CleanupModal } from "./CleanupModal";
import {
  about as fetchAbout,
  cancelTask,
  checkOwnUpdate,
  checkUpdates,
  cachesFound,
  chooseFile,
  errorMessage,
  lastScan,
  leftoversFound,
  lastUpdateCheck,
  onOpenFile,
  onScanProgress,
  onTask,
  orphansFound,
  restartApp,
  scan as runFreshScan,
  storage as readStorage,
  takeOpenedFile,
  tasks as listTasks,
} from "./api";
import { activeCount, CHANGE_DOING_TEXT, isActive, mergeTask, taskStateText } from "./changes";
import { SetupDialog, ShortcutsDialog } from "./Dialogs";
import { Drawer } from "./Drawer";
import { Environment } from "./Environment";
import { EnvModal, type EnvTarget } from "./EnvModal";
import { HoldModal, type HoldTarget } from "./HoldModal";
import { IconModal, type IconTarget } from "./IconModal";
import { DownloadModal, Install, type DownloadTarget } from "./Install";
import { FirstScan, Library, type Stale } from "./Library";
import {
  DEFAULT_SORT,
  displayName,
  groupByKey,
  groupsWithShown,
  isShown,
  isUsersChoice,
  libraryRows,
  rowCounts,
  packageIcon,
  packageKey,
  withoutSources,
  type Sort,
  type SourceFilter,
} from "./library";
import { RemoveModal } from "./RemoveModal";
import { browserStore, followTheme, readSettings, writeSetting, type Settings as SettingsValues } from "./settings";
import { Settings } from "./Settings";
import { Storage } from "./Storage";
import { StartupModal } from "./StartupModal";
import { StartupView, type StartupTarget } from "./StartupView";
import { Help } from "./Help";
import { HomeContext } from "./home";
import { Sidebar, type View } from "./Sidebar";
import { Toasts, type Toast } from "./Toasts";
import { Dashboard, useHomeData, type HomeData } from "./Dashboard";
import { slotOf } from "./dashboard";
import { useKept } from "./useKept";
import { NotesModal, Updates } from "./Updates";
import { updateKey } from "./updates";
import { UpdateModal, type UpdateTarget } from "./UpdateModal";
import type { About, Launcher, OwnCheck, Package, Scan, SourceInfo, SourceReport, Task, Update, UpdateCheck } from "./types";

const store = browserStore();

/** Dialogs over the whole window besides the removal review. */
type Dialog = "setup" | "shortcuts";

export default function App() {
  const [settings, setSettings] = useState<SettingsValues>(() => readSettings(store));
  const [dialog, setDialog] = useState<Dialog | null>(() => (settings.setupDone ? null : "setup"));
  const [about, setAbout] = useState<About | null>(null);
  const [aboutError, setAboutError] = useState<string | null>(null);
  // One status region for the scan and the changes, read out politely.
  const [announcement, setAnnouncement] = useState("");

  const [view, setView] = useState<View>("home");
  const [opened, setOpened] = useState<{ path: string } | null>(null);
  const [scan, setScan] = useState<Scan | null>(null);
  const [stale, setStale] = useState<Stale | null>(null);
  const [scanning, setScanning] = useState(false);
  const [progress, setProgress] = useState<SourceReport[]>([]);
  const [error, setError] = useState<string | null>(null);

  const [filter, setFilter] = useState<SourceFilter>({ kind: "all" });
  const [showComponents, setShowComponents] = useState(settings.showComponents);
  const [sort, setSort] = useState<Sort>(DEFAULT_SORT);
  const [query, setQuery] = useState("");
  const [cursor, setCursor] = useState(0);
  const [openKey, setOpenKey] = useState<string | null>(null);
  const [drawerKey, setDrawerKey] = useState<string | null>(null);
  const [removeKey, setRemoveKey] = useState<string | null>(null);
  const [iconTarget, setIconTarget] = useState<IconTarget | null>(null);
  const [holdTarget, setHoldTarget] = useState<HoldTarget | null>(null);
  // The updates under review: `items` null is "Update all".
  const [updating, setUpdating] = useState<UpdateTarget | null>(null);
  const [notesOf, setNotesOf] = useState<Update | null>(null);
  const [downloadTarget, setDownloadTarget] = useState<DownloadTarget | null>(null);
  const [envTarget, setEnvTarget] = useState<EnvTarget | null>(null);
  const [cleanupTarget, setCleanupTarget] = useState<CleanupTarget | null>(null);
  const [startupTarget, setStartupTarget] = useState<StartupTarget | null>(null);
  // A review over the drawer or the view: removing the item, a new icon, a hold, updates, release notes, a download,
  // a change to the environment, a cleaning, a change to what starts at login or to a default app.
  const reviewing =
    removeKey !== null ||
    iconTarget !== null ||
    holdTarget !== null ||
    updating !== null ||
    notesOf !== null ||
    downloadTarget !== null ||
    envTarget !== null ||
    cleanupTarget !== null ||
    startupTarget !== null;

  const [updateCheck, setUpdateCheck] = useState<UpdateCheck | null>(null);
  const [ownCheck, setOwnCheck] = useState<OwnCheck | null>(null);
  const [checkingOwn, setCheckingOwn] = useState(false);
  const [ownError, setOwnError] = useState<string | null>(null);
  const [updateError, setUpdateError] = useState<string | null>(null);
  const [checkingUpdates, setCheckingUpdates] = useState(false);

  const [tasks, setTasks] = useState<Task[]>([]);
  const [tasksError, setTasksError] = useState<string | null>(null);
  const [historyVersion, setHistoryVersion] = useState(0);
  // Changes when a change that may touch the startup files ends, so the Environment view reads them again.
  const [envVersion, setEnvVersion] = useState(0);
  // Changes when a change that may touch what Cleanup, Startup & defaults and Storage list ends.
  const [housekeepingVersion, setHousekeepingVersion] = useState(0);
  const home = useHomeData(view === "home", housekeepingVersion);
  // What the slow views keep while another is open: read when first shown and again after a change, a refresh or ten
  // minutes (D79), not every time the view is opened. Home and Cleanup share the three listings.
  const listing = view === "home" || view === "cleanup";
  const leftovers = useKept(leftoversFound, listing, housekeepingVersion);
  const caches = useKept(cachesFound, listing, housekeepingVersion);
  const orphans = useKept(orphansFound, listing, housekeepingVersion);
  const measured = useKept(() => readStorage(true), view === "storage", housekeepingVersion, {
    first: () => readStorage(false),
    madeAt: (result) => result.measured_at,
  });
  const homeData = useMemo<HomeData>(
    () => ({ ...home.data, leftovers: slotOf(leftovers), caches: slotOf(caches), orphans: slotOf(orphans) }),
    [home.data, leftovers, caches, orphans],
  );
  const [toasts, setToasts] = useState<Toast[]>([]);

  const searchRef = useRef<HTMLInputElement>(null);
  const mainRef = useRef<HTMLElement>(null);
  // The search box is on the Library alone: "/" from another view goes there and then focuses it.
  const focusSearchSoon = useRef(false);
  const rowRefs = useRef<(HTMLButtonElement | null)[]>([]);
  const returnFocus = useRef<HTMLElement | null>(null);
  const modalReturnFocus = useRef<HTMLElement | null>(null);
  const scanningNow = useRef(false);
  const tasksNow = useRef<Task[]>([]);
  const nextToast = useRef(0);
  // The install of Housekeeper whose window starts the new version by itself.
  const restartingFor = useRef<number | null>(null);

  const changeSettings = useCallback((patch: Partial<SettingsValues>) => {
    setSettings((current) => ({ ...current, ...patch }));
    for (const key of Object.keys(patch) as (keyof SettingsValues)[]) writeSetting(store, key, patch[key] as never);
    if (patch.showComponents !== undefined) {
      setShowComponents(patch.showComponents);
      setCursor(0);
    }
  }, []);

  useEffect(() => followTheme(settings.theme), [settings.theme]);

  const finishSetup = useCallback(() => {
    changeSettings({ setupDone: true });
    setDialog(null);
  }, [changeSettings]);

  const loadAbout = useCallback(async () => {
    setAboutError(null);
    try {
      setAbout(await fetchAbout());
    } catch (failure) {
      setAboutError(errorMessage(failure));
    }
  }, []);

  useEffect(() => {
    void loadAbout();
  }, [loadAbout]);

  const rescan = useCallback(async () => {
    if (scanningNow.current) return;
    scanningNow.current = true;
    setScanning(true);
    setProgress([]);
    setAnnouncement("Scanning this computer…");
    let unlisten: UnlistenFn | undefined;
    try {
      unlisten = await onScanProgress((report) => setProgress((reports) => [...reports, report]));
      setScan(await runFreshScan());
      setStale(null);
      setError(null);
      setAnnouncement("Scan finished.");
    } catch (failure) {
      setError(errorMessage(failure));
      setAnnouncement("The scan failed.");
    } finally {
      unlisten?.();
      scanningNow.current = false;
      setScanning(false);
    }
  }, []);

  // Show the stored scan at once, then refresh it (D39). The ref keeps StrictMode's second mount from scanning twice.
  const started = useRef(false);
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    void (async () => {
      try {
        const stored = await lastScan();
        if (stored) {
          setScan(stored.scan);
          setStale({ savedAt: stored.saved_at, changed: stored.changed });
        }
      } catch (failure) {
        setError(errorMessage(failure));
      }
      await rescan();
    })();
  }, [rescan]);

  // The last update check, shown at once; a new one is made only when asked for (it reaches the network, D57).
  const loadUpdateCheck = useCallback(async () => {
    try {
      setUpdateCheck(await lastUpdateCheck());
    } catch (failure) {
      setUpdateError(errorMessage(failure));
    }
  }, []);

  useEffect(() => {
    void loadUpdateCheck();
  }, [loadUpdateCheck]);

  // A check of Housekeeper alone, from About: no package manager is asked. The stored check it brings up to date is read
  // again, so Updates and Home show the same.
  const runOwnCheck = useCallback(async () => {
    setCheckingOwn(true);
    setOwnError(null);
    setAnnouncement("Checking for a new version of Housekeeper…");
    try {
      const result = await checkOwnUpdate();
      setOwnCheck(result);
      if (result.error !== undefined) setOwnError(result.error);
      else {
        void loadUpdateCheck();
        setAnnouncement(result.update ? `Housekeeper ${result.update.version} is available.` : "No newer Housekeeper was found.");
      }
    } catch (failure) {
      setOwnError(errorMessage(failure));
      setAnnouncement("The check for a new Housekeeper failed.");
    } finally {
      setCheckingOwn(false);
    }
  }, [loadUpdateCheck]);

  const runUpdateCheck = useCallback(async () => {
    setCheckingUpdates(true);
    setUpdateError(null);
    setAnnouncement("Checking for updates…");
    try {
      const check = await checkUpdates();
      setUpdateCheck(check);
      setAnnouncement(`Update check finished: ${check.updates.length} available.`);
    } catch (failure) {
      setUpdateError(errorMessage(failure));
      setAnnouncement("The update check failed.");
    } finally {
      setCheckingUpdates(false);
    }
  }, []);

  const dismissToast = useCallback((id: number) => setToasts((list) => list.filter((toast) => toast.id !== id)), []);
  const showToast = useCallback((toast: Omit<Toast, "id">) => {
    nextToast.current += 1;
    const id = nextToast.current;
    setToasts((list) => [...list, { ...toast, id }]);
  }, []);

  const openActivity = useCallback(() => {
    setRemoveKey(null);
    setOpenKey(null);
    setView("activity");
  }, []);

  /**
   * Takes a task's latest state. One heard of as it ended (not from the list fetched at start) means the history grew,
   * and, when steps ran, that the Library is out of date.
   */
  const takeTask = useCallback(
    (task: Task, live: boolean) => {
      const before = tasksNow.current.find((known) => known.id === task.id);
      const next = mergeTask(tasksNow.current, task);
      if (next === tasksNow.current) return;
      tasksNow.current = next;
      setTasks(next);
      if (live && (!before || taskStateText(before.state) !== taskStateText(task.state)))
        setAnnouncement(`${task.title}: ${taskStateText(task.state)}`);
      if (!live || isActive(task) || (before && !isActive(before))) return;
      setHistoryVersion((version) => version + 1);
      if (task.change === "environment" || task.change === "undo" || task.change === "remove")
        setEnvVersion((version) => version + 1);
      setHousekeepingVersion((version) => version + 1);
      if (task.state.state === "finished" && task.state.outcome !== "not-done") void rescan();
      // Housekeeper installed over itself keeps running as the version it started as. The window that installed it
      // starts the new one by itself; for any other install a toast offers to.
      if (
        task.change === "install" &&
        task.state.state === "finished" &&
        task.state.outcome === "done" &&
        task.title.toLowerCase() === "housekeeper" &&
        task.id !== restartingFor.current
      )
        showToast({
          text: "Housekeeper was updated. Restart it to use the new version.",
          action: { label: "Restart now", onClick: () => void restartApp(task.id).catch((failure) => showToast({ text: errorMessage(failure) })) },
        });
      if (task.change !== "update" || task.state.state !== "finished" || task.state.outcome !== "done") return;
      // A done update leaves the stored check; its downloads wait in Activity for their install review.
      void loadUpdateCheck();
      // The download is not the update: the file still has to be installed. One file (Housekeeper's own update) opens
      // its install review at once; several wait in Activity, where "Review install…" is offered for each.
      if (task.installs.length === 1)
        setDownloadTarget({ task: task.id, index: 0, file: task.installs[0].file, own: task.own });
      else if (task.installs.length > 1)
        showToast({
          text: `${task.title}: downloaded — review the installs in Activity`,
          action: { label: "Open Activity", onClick: openActivity },
        });
    },
    [rescan, loadUpdateCheck, showToast, openActivity],
  );

  // An installer the desktop asked the app to open ("Open with" on a file): it came with the start, or arrives later
  // while the app runs. Install from file reviews it like a dropped one.
  useEffect(() => {
    let current = true;
    let unlisten: UnlistenFn | undefined;
    const takeOpened = async () => {
      const path = await takeOpenedFile();
      if (!current || path === null) return;
      setOpened({ path });
      setView("install");
    };
    void (async () => {
      const stop = await onOpenFile(() => void takeOpened());
      if (!current) return stop();
      unlisten = stop;
      await takeOpened();
    })();
    return () => {
      current = false;
      unlisten?.();
    };
  }, []);

  // Listen first, then fetch, so no change is missed between the two.
  useEffect(() => {
    let current = true;
    let unlisten: UnlistenFn | undefined;
    void (async () => {
      try {
        const stop = await onTask((task) => takeTask(task, true));
        if (!current) return stop();
        unlisten = stop;
        for (const task of await listTasks()) if (current) takeTask(task, false);
      } catch (failure) {
        if (current) setTasksError(errorMessage(failure));
      }
    })();
    return () => {
      current = false;
      unlisten?.();
    };
  }, [takeTask]);

  /** Changes were queued: show them in Activity's list and say where to follow them. */
  const queuedAll = useCallback(
    (queued: Task[]) => {
      for (const task of queued) takeTask(task, true);
      if (queued.length === 0) return;
      const [first] = queued;
      const text =
        queued.length === 1
          ? `${CHANGE_DOING_TEXT[first.change]} ${first.title}`
          : `${CHANGE_DOING_TEXT[first.change]} ${queued.length} sources`;
      // The toast stays clickable over the drawer and the reviews; leaving for Activity closes them.
      showToast({ text: `${text} — follow it in Activity`, action: { label: "Open Activity", onClick: openActivity } });
    },
    [takeTask, showToast, openActivity],
  );

  const queued = useCallback((task: Task) => queuedAll([task]), [queuedAll]);

  const cancel = useCallback(async (id: number) => takeTask(await cancelTask(id), true), [takeTask]);

  const sources: SourceInfo[] = useMemo(() => scan?.sources ?? [], [scan]);
  const sourceOf = useCallback(
    (id: string): SourceInfo => sources.find((source) => source.id === id) ?? { id, label: id, kind: "manual" },
    [sources],
  );
  const packages = useMemo(() => scan?.packages ?? [], [scan]);
  const hidden = useMemo(() => new Set(settings.hiddenSources), [settings.hiddenSources]);
  // Installed leaves out the sources hidden in Settings everywhere: counts, chips, rows, stats and groups.
  const visible = useMemo(() => withoutSources(packages, scan?.groups ?? [], hidden), [packages, scan, hidden]);
  const shownFilter = useMemo<SourceFilter>(
    () => (filter.kind === "source" && hidden.has(filter.id) ? { kind: "all" } : filter),
    [filter, hidden],
  );
  const shown = useMemo(
    () => visible.packages.filter((pkg) => isShown(pkg, showComponents)),
    [visible, showComponents],
  );
  // The updates the last check found, by the item they are for.
  const updateOf = useMemo(
    () => new Map((updateCheck?.updates ?? []).map((update) => [updateKey(update), update])),
    [updateCheck],
  );
  const updatable = useMemo(() => new Set(updateOf.keys()), [updateOf]);
  const rows = useMemo(
    () =>
      libraryRows(visible.packages, visible.groups, { showComponents, filter: shownFilter, query, sort, updatable }, (id) =>
        sourceOf(id).label,
      ),
    [visible, showComponents, shownFilter, query, sort, sourceOf, updatable],
  );
  const counts = useMemo(
    () => rowCounts(visible.packages, visible.groups, showComponents, query, updatable),
    [visible, showComponents, query, updatable],
  );
  const groupOf = useMemo(() => groupByKey(visible.groups), [visible]);
  const groupsShown = useMemo(
    () => groupsWithShown(visible.groups, visible.packages, showComponents),
    [visible, showComponents],
  );
  const byKey = useMemo(() => new Map(packages.map((pkg) => [packageKey(pkg), pkg])), [packages]);

  const cursorIndex = Math.max(0, Math.min(cursor, rows.length - 1));
  rowRefs.current.length = rows.length;

  const changeFilter = (next: SourceFilter) => {
    setFilter(next);
    setCursor(0);
    setView("library");
  };

  const openPackage = useCallback(
    (key: string) => {
      if (openKey === null) returnFocus.current = document.activeElement as HTMLElement | null;
      const index = rows.findIndex((pkg) => packageKey(pkg) === key);
      if (index >= 0) setCursor(index);
      setOpenKey(key);
      setDrawerKey(key);
    },
    [openKey, rows],
  );

  const closeDrawer = useCallback(() => setOpenKey(null), []);

  /** Opens an item of the Storage view in the Library's drawer, when the scan has it. */
  const openStorageItem = useCallback(
    (key: string) => {
      if (!byKey.has(key)) {
        showToast({ text: "That item is not in the list of installed apps (it may be hidden in Settings)." });
        return;
      }
      setView("library");
      openPackage(key);
    },
    [byKey, openPackage, showToast],
  );

  // Each view starts at its top: the one container scrolls them all.
  useEffect(() => {
    mainRef.current?.scrollTo({ top: 0 });
    if (view === "library" && focusSearchSoon.current) {
      focusSearchSoon.current = false;
      searchRef.current?.focus();
    }
  }, [view]);

  const openRemoval = useCallback((key: string) => {
    modalReturnFocus.current = document.activeElement as HTMLElement | null;
    setRemoveKey(key);
  }, []);

  const removalQueued = useCallback(
    (task: Task) => {
      setRemoveKey(null);
      setOpenKey(null);
      queued(task);
    },
    [queued],
  );

  /**
   * A new icon for the drawer's item: the image is chosen first, with the desktop's file chooser, then reviewed. Its
   * own icon back is reviewed at once.
   */
  const openIcon = useCallback(
    async (pkg: Package, launcher: Launcher, restore: boolean) => {
      modalReturnFocus.current = document.activeElement as HTMLElement | null;
      let image: string | null = null;
      if (!restore) {
        try {
          image = await chooseFile("icon");
        } catch (failure) {
          showToast({ text: `The file chooser could not be opened: ${errorMessage(failure)}` });
          return;
        }
        if (image === null) return;
      }
      setIconTarget({ itemKey: packageKey(pkg), title: displayName(pkg), launcher, image });
    },
    [showToast],
  );

  const iconQueued = useCallback(
    (task: Task) => {
      setIconTarget(null);
      queued(task);
    },
    [queued],
  );

  const holdQueued = useCallback(
    (task: Task) => {
      setHoldTarget(null);
      queued(task);
    },
    [queued],
  );

  const updatesQueued = useCallback(
    (tasks: Task[]) => {
      setUpdating(null);
      queuedAll(tasks);
    },
    [queuedAll],
  );

  const downloadQueued = useCallback(
    (task: Task) => {
      setDownloadTarget(null);
      queued(task);
    },
    [queued],
  );
  // The install of Housekeeper itself stays in its window, which starts the new version when it is done.
  const ownQueued = useCallback(
    (task: Task) => {
      restartingFor.current = task.id;
      queued(task);
    },
    [queued],
  );

  const envQueued = useCallback(
    (task: Task) => {
      setEnvTarget(null);
      queued(task);
    },
    [queued],
  );

  const cleanupQueued = useCallback(
    (queuedTasks: Task[]) => {
      setCleanupTarget(null);
      queuedAll(queuedTasks);
    },
    [queuedAll],
  );

  const startupQueued = useCallback(
    (task: Task) => {
      setStartupTarget(null);
      queued(task);
    },
    [queued],
  );

  // Back to where the drawer was opened from, once the window is no longer inert.
  useEffect(() => {
    if (openKey !== null) return;
    const target = returnFocus.current;
    returnFocus.current = null;
    if (target?.isConnected) target.focus();
  }, [openKey]);

  // Back to the drawer's button when a review is cancelled; after a removal is queued the drawer closes instead.
  useEffect(() => {
    if (reviewing) return;
    const target = modalReturnFocus.current;
    modalReturnFocus.current = null;
    if (openKey !== null && target?.isConnected) target.focus();
  }, [reviewing, openKey]);

  useEffect(() => {
    // Dialogs handle their own keys.
    if (reviewing || dialog !== null) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        if (openKey !== null) {
          event.preventDefault();
          closeDrawer();
        }
        return;
      }
      if (openKey !== null || event.ctrlKey || event.metaKey || event.altKey) return;
      const target = event.target as HTMLElement;
      if (target.closest("input, select, textarea, [contenteditable]")) return;
      if (event.key === "?") {
        event.preventDefault();
        setDialog("shortcuts");
        return;
      }
      if (event.key === "/") {
        event.preventDefault();
        if (view === "library") {
          searchRef.current?.focus();
        } else {
          focusSearchSoon.current = true;
          setView("library");
        }
        return;
      }
      if (view !== "library") return;
      const move = (step: number) => {
        event.preventDefault();
        if (rows.length === 0) return;
        const next = Math.max(0, Math.min(rows.length - 1, cursorIndex + step));
        setCursor(next);
        rowRefs.current[next]?.focus();
      };
      if (event.key === "j" || event.key === "ArrowDown") {
        move(1);
      } else if (event.key === "k" || event.key === "ArrowUp") {
        move(-1);
      } else if (event.key === "Enter" && target.tagName !== "BUTTON" && rows[cursorIndex]) {
        // A focused button opens on its own click.
        event.preventDefault();
        openPackage(packageKey(rows[cursorIndex]));
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [reviewing, dialog, view, openKey, rows, cursorIndex, closeDrawer, openPackage]);

  const total = scan?.sources.length;
  const scanLabel = !scanning
    ? "⟳ Rescan"
    : total
      ? `Scanning… ${progress.length} of ${total}`
      : `Scanning… ${progress.length} source${progress.length === 1 ? "" : "s"}`;

  const drawerPackage: Package | undefined = drawerKey !== null ? byKey.get(drawerKey) : undefined;

  return (
    <HomeContext.Provider value={about?.home ?? ""}>
      <div className="window" inert={openKey !== null || reviewing || dialog !== null}>
        <Sidebar
          system={scan?.system ?? null}
          shown={shown}
          sources={sources}
          sourceOf={sourceOf}
          filter={shownFilter}
          onFilter={changeFilter}
          view={view}
          onView={setView}
          activeTasks={activeCount(tasks)}
          updates={updateCheck ? updateCheck.updates.length : null}
        />
        <div className="main-col">
          <header className="topbar">
            {view === "library" && (
              <div className="global-search">
                <svg className="ic" viewBox="0 0 24 24" aria-hidden="true">
                  <circle cx="11" cy="11" r="7" />
                  <path d="M20 20l-4-4" />
                </svg>
                <input
                  ref={searchRef}
                  type="search"
                  placeholder="Search installed apps"
                  aria-label="Search installed apps"
                  autoComplete="off"
                  value={query}
                  onChange={(event) => {
                    setQuery(event.target.value);
                    setCursor(0);
                  }}
                />
                <span className="kbd" aria-hidden="true">
                  /
                </span>
              </div>
            )}
            <div className="spacer" />
            <button
              type="button"
              className="btn small"
              onClick={() => void rescan()}
              disabled={scanning}
              title="Scan every source again"
            >
              {scanLabel}
            </button>
          </header>
          <main className="main" ref={mainRef}>
            {view === "home" && scan ? (
              <Dashboard
                system={scan.system}
                shown={shown}
                sourceOf={sourceOf}
                installedTwice={groupsShown.length}
                check={updateCheck}
                checking={checkingUpdates}
                onCheck={() => void runUpdateCheck()}
                activeTasks={activeCount(tasks)}
                data={homeData}
                onReload={() => {
                  home.reload();
                  leftovers.reload();
                  caches.reload();
                  orphans.reload();
                }}
                onView={setView}
                onSearch={(text) => {
                  setQuery(text);
                  setCursor(0);
                  setFilter({ kind: "all" });
                  setView("library");
                }}
              />
            ) : view === "storage" ? (
              <Storage kept={measured} sourceOf={sourceOf} onOpenItem={openStorageItem} />
            ) : view === "cleanup" ? (
              <Cleanup
                leftovers={leftovers}
                caches={caches}
                orphans={orphans}
                onReview={(target) => {
                  modalReturnFocus.current = document.activeElement as HTMLElement | null;
                  setCleanupTarget(target);
                }}
              />
            ) : view === "startup" ? (
              <StartupView
                version={housekeepingVersion}
                onReview={(target) => {
                  modalReturnFocus.current = document.activeElement as HTMLElement | null;
                  setStartupTarget(target);
                }}
              />
            ) : view === "environment" ? (
              <Environment version={envVersion} home={about?.home ?? ""} onReview={setEnvTarget} />
            ) : view === "updates" ? (
              <Updates
                check={updateCheck}
                checking={checkingUpdates}
                error={updateError}
                onCheck={() => void runUpdateCheck()}
                updaters={about?.updaters ?? []}
                onUpdate={(items) => setUpdating({ items, allowRemovals: [] })}
                onNotes={setNotesOf}
                isApp={(update) => {
                  const pkg = byKey.get(updateKey(update));
                  // An update of something the scan does not list is shown: it is not known to be a library.
                  return pkg === undefined || isUsersChoice(pkg);
                }}
              />
            ) : view === "install" ? (
              <Install onQueued={queued} opened={opened} onOpenedTaken={() => setOpened(null)} />
            ) : view === "activity" ? (
              <Activity
                tasks={tasks}
                error={tasksError}
                onCancel={cancel}
                onInstallDownload={setDownloadTarget}
                onUpdateAgain={setUpdating}
                historyVersion={historyVersion}
                onUndo={(number, title) => setEnvTarget({ kind: "undo", number, title })}
              />
            ) : view === "settings" ? (
              <Settings
                settings={settings}
                onChange={changeSettings}
                about={about}
                aboutError={aboutError}
                onRetryAbout={() => void loadAbout()}
              />
            ) : view === "help" ? (
              <Help
                about={about}
                aboutError={aboutError}
                onRetryAbout={() => void loadAbout()}
                onSetup={() => setDialog("setup")}
                check={updateCheck}
                own={ownCheck}
                checking={checkingOwn}
                checkError={ownError}
                onCheck={() => void runOwnCheck()}
                onUpdate={(items) => setUpdating({ items, allowRemovals: [] })}
              />
            ) : scan ? (
              <Library
                scan={scan}
                stale={stale}
                scanning={scanning}
                error={error}
                onRetry={() => void rescan()}
                shown={shown}
                rows={rows}
                groupsShown={groupsShown}
                groupOf={groupOf}
                sources={sources}
                sourceOf={sourceOf}
                filter={shownFilter}
                onFilter={changeFilter}
                showComponents={showComponents}
                onShowComponents={(show) => {
                  setShowComponents(show);
                  setCursor(0);
                }}
                sort={sort}
                onSort={setSort}
                query={query}
                cursor={cursorIndex}
                onCursor={setCursor}
                selected={openKey}
                onOpen={openPackage}
                rowRefs={rowRefs}
                hidden={hidden}
                counts={counts}
                updateOf={updateOf}
                onClearQuery={() => setQuery("")}
              />
            ) : (
              <FirstScan progress={progress} scanning={scanning} error={error} onRetry={() => void rescan()} />
            )}
          </main>
        </div>
      </div>
      <Drawer
        pkg={drawerPackage}
        open={openKey !== null && drawerPackage !== undefined}
        group={drawerKey !== null ? groupOf.get(drawerKey) : undefined}
        packageOf={(key) => byKey.get(key)}
        sourceOf={sourceOf}
        onOpen={openPackage}
        onClose={closeDrawer}
        onRemove={openRemoval}
        onIcon={(launcher, restore) => {
          if (drawerPackage) void openIcon(drawerPackage, launcher, restore);
        }}
        update={drawerKey !== null ? updateOf.get(drawerKey) : undefined}
        onUpdate={(key) => setUpdating({ items: [key], allowRemovals: [] })}
        onNotes={setNotesOf}
        canHold={
          drawerPackage !== undefined &&
          (about?.updaters ?? []).some((updater) => updater.source === drawerPackage.source && updater.holds)
        }
        onHold={(key, hold) => {
          const pkg = byKey.get(key);
          if (!pkg) return;
          modalReturnFocus.current = document.activeElement as HTMLElement | null;
          setHoldTarget({ itemKey: key, title: displayName(pkg), icon: packageIcon(pkg), hold });
        }}
        blocked={reviewing || dialog !== null}
      />
      {removeKey !== null && (
        <RemoveModal
          itemKey={removeKey}
          pkg={byKey.get(removeKey)}
          sourceOf={sourceOf}
          onCancel={() => setRemoveKey(null)}
          onQueued={removalQueued}
        />
      )}
      {iconTarget !== null && (
        <IconModal target={iconTarget} onCancel={() => setIconTarget(null)} onQueued={iconQueued} />
      )}
      {holdTarget !== null && (
        <HoldModal target={holdTarget} onCancel={() => setHoldTarget(null)} onQueued={holdQueued} />
      )}
      {updating !== null && (
        <UpdateModal
          target={updating}
          onCancel={() => setUpdating(null)}
          onQueued={updatesQueued}
          onChecked={setUpdateCheck}
        />
      )}
      {notesOf !== null && <NotesModal update={notesOf} onClose={() => setNotesOf(null)} />}
      {downloadTarget !== null && (
        <DownloadModal
          target={downloadTarget}
          tasks={tasks}
          onCancel={() => setDownloadTarget(null)}
          onQueued={downloadTarget.own ? ownQueued : downloadQueued}
          onRestart={restartApp}
        />
      )}
      {envTarget !== null && (
        <EnvModal target={envTarget} home={about?.home ?? ""} onCancel={() => setEnvTarget(null)} onQueued={envQueued} />
      )}
      {cleanupTarget !== null && (
        <CleanupModal target={cleanupTarget} onCancel={() => setCleanupTarget(null)} onQueued={cleanupQueued} />
      )}
      {startupTarget !== null && (
        <StartupModal target={startupTarget} onCancel={() => setStartupTarget(null)} onQueued={startupQueued} />
      )}
      {dialog === "setup" && (
        <SetupDialog
          about={about}
          aboutError={aboutError}
          theme={settings.theme}
          onTheme={(theme) => changeSettings({ theme })}
          onDone={finishSetup}
        />
      )}
      {dialog === "shortcuts" && <ShortcutsDialog onClose={() => setDialog(null)} />}
      <Toasts toasts={toasts} onDismiss={dismissToast} />
      <div className="sr-only" role="status" aria-live="polite">
        {announcement}
      </div>
    </HomeContext.Provider>
  );
}
