import { Fragment, useEffect, useRef, useState, type ReactNode } from "react";
import { lastSign } from "./api";
import {
  describeShared,
  displayName,
  formatDate,
  formatSize,
  KIND_LABELS,
  packageIcon,
  packageKey,
  REASON_LABELS,
} from "./library";
import { CodeSpans, SmallIcon, SourceBadge, Tile } from "./parts";
import { signText, type AppGroup, type LastSign, type Launcher, type Package, type SourceInfo, type Update } from "./types";
import { versionText } from "./updates";

interface Props {
  /** The package to show; kept while closing so the drawer slides out with it. */
  pkg: Package | undefined;
  open: boolean;
  group: AppGroup | undefined;
  packageOf: (key: string) => Package | undefined;
  sourceOf: (id: string) => SourceInfo;
  onOpen: (key: string) => void;
  onClose: () => void;
  /** Opens the removal review for the package shown. */
  onRemove: (key: string) => void;
  /** Opens the review of a new icon for `launcher` of the package shown, or of its own put back. */
  onIcon: (launcher: Launcher, restore: boolean) => void;
  /** The update the last check found for the package shown. */
  update: Update | undefined;
  /** Opens the update review for the package (`source:id`). */
  onUpdate: (key: string) => void;
  /** Opens what is new in `update`. */
  onNotes: (update: Update) => void;
  /** The package's tool keeps holds Housekeeper can change (D60). */
  canHold: boolean;
  /** Opens the review of holding the package shown at its version (`hold`) or releasing it. */
  onHold: (key: string, hold: boolean) => void;
  /** A dialog over the drawer is open. */
  blocked: boolean;
}

export function Drawer(props: Props) {
  const { pkg, open, group, packageOf, sourceOf, onOpen, onClose, onRemove, onIcon, update, onUpdate, onNotes, canHold, onHold, blocked } = props;
  const closeRef = useRef<HTMLButtonElement>(null);
  const key = pkg ? packageKey(pkg) : null;
  useEffect(() => {
    if (open) closeRef.current?.focus();
  }, [open, key]);

  const others = group
    ? group.packages
        .filter((other) => other !== key)
        .flatMap((other) => {
          const found = packageOf(other);
          return found ? [found] : [];
        })
    : [];

  return (
    <>
      <div className={`scrim${open ? " open" : ""}`} onClick={onClose} aria-hidden="true" />
      <div
        className={`drawer${open ? " open" : ""}`}
        role="dialog"
        aria-modal="true"
        aria-labelledby="drawer-title"
        aria-hidden={!open}
        inert={!open || blocked}
      >
        {pkg && (
          <>
            <div className="drawer-head">
              <Tile name={displayName(pkg)} icon={packageIcon(pkg)} />
              <div>
                <h2 id="drawer-title">{displayName(pkg)}</h2>
                <SourceBadge source={sourceOf(pkg.source)} />
                {pkg.version && <span className="ver">{pkg.version}</span>}
              </div>
              <button type="button" className="close-x" ref={closeRef} onClick={onClose} aria-label="Close">
                ✕
              </button>
            </div>
            <div className="drawer-body">
              {update && (
                <div className="callout info">
                  <b>{update.security ? "Security update available." : "Update available."}</b>{" "}
                  <span className="mono">{versionText(update.installed, update.version)}</span>
                  <div className="callout-actions">
                    <button type="button" className="btn small primary" onClick={() => onUpdate(packageKey(pkg))}>
                      Update…
                    </button>
                    <button type="button" className="btn small" onClick={() => onNotes(update)}>
                      What's new
                    </button>
                  </div>
                </div>
              )}
              {others.length > 0 && group && (
                <div className="callout warn">
                  <b>Installed more than once.</b> Also installed as:
                  <ul>
                    {others.map((other) => (
                      <li key={packageKey(other)}>
                        <button type="button" className="link" onClick={() => onOpen(packageKey(other))}>
                          {displayName(other)} ({sourceOf(other.source).label})
                        </button>
                      </li>
                    ))}
                  </ul>
                  {group.shared.length > 0 && <div>They share {describeShared(group.shared)}.</div>}
                </div>
              )}
              {pkg.protected && (
                <div className="callout info">
                  <b>Protected.</b> {pkg.protected}
                </div>
              )}
              {pkg.held && (
                <div className="callout info">
                  <b>Held.</b> Updates leave it at its version: {pkg.held}.
                </div>
              )}
              <Details pkg={pkg} source={sourceOf(pkg.source)} />
            </div>
            <div className="drawer-foot">
              <IconButtons pkg={pkg} onIcon={onIcon} />
              {canHold && (
                <button type="button" className="btn" onClick={() => onHold(packageKey(pkg), !pkg.held)}>
                  {pkg.held ? "Release hold…" : "Hold at this version…"}
                </button>
              )}
              <button type="button" className="btn danger" onClick={() => onRemove(packageKey(pkg))}>
                Remove…
              </button>
            </div>
          </>
        )}
      </div>
    </>
  );
}

/**
 * Changing the icon of the app's menu entry, the first one menus show. Putting its own back is offered when a user's
 * copy of the entry hides another, as Housekeeper's copy does; the review says whether it is Housekeeper's.
 */
function IconButtons({ pkg, onIcon }: { pkg: Package; onIcon: (launcher: Launcher, restore: boolean) => void }) {
  const launcher = pkg.launchers.find((candidate) => !candidate.hidden);
  if (!launcher) return null;
  return (
    <>
      <button type="button" className="btn" onClick={() => onIcon(launcher, false)}>
        Change icon…
      </button>
      {(launcher.shadows?.length ?? 0) > 0 && (
        <button type="button" className="btn" onClick={() => onIcon(launcher, true)}>
          Restore original icon
        </button>
      )}
    </>
  );
}

/** The latest sign that the item `key` was used; `null` until it is read, and when there is none (D74). */
function useLastSign(key: string): LastSign | null {
  const [read, setRead] = useState<{ key: string; sign: LastSign | null } | null>(null);
  useEffect(() => {
    let current = true;
    lastSign(key).then(
      (sign) => {
        if (current) setRead({ key, sign });
      },
      // A sign is a nicety: when it cannot be read the row is left out.
      () => {},
    );
    return () => {
      current = false;
    };
  }, [key]);
  return read !== null && read.key === key ? read.sign : null;
}

function Details({ pkg, source }: { pkg: Package; source: SourceInfo }) {
  const sign = useLastSign(packageKey(pkg));
  const rows: [string, ReactNode, boolean?][] = [
    [
      "Source",
      <>
        {source.label}
        {source.evidence && (
          <span className="dim">
            {" · "}
            <CodeSpans text={source.evidence} />
          </span>
        )}
      </>,
    ],
    ["Package ID", pkg.id, true],
    ["Name", pkg.name],
    ["Summary", pkg.summary],
    ["Origin", pkg.origin],
    ["Location", pkg.location, true],
    ["Commands", pkg.commands.length > 0 ? pkg.commands.join(", ") : null, true],
    [
      "Menu entries",
      pkg.launchers.length > 0 ? (
        <ul>
          {pkg.launchers.map((launcher) => (
            <li key={launcher.id}>
              <SmallIcon icon={launcher.icon} /> {launcher.name} <span className="dim mono">{launcher.id}</span>
              {launcher.hidden && (
                <>
                  {" "}
                  <span className="pill">hidden</span>
                </>
              )}
            </li>
          ))}
        </ul>
      ) : null,
    ],
    ["AppStream IDs", pkg.app_ids.length > 0 ? pkg.app_ids.join(", ") : null, true],
    ["Size", pkg.size_bytes !== null ? formatSize(pkg.size_bytes) : null],
    ["Scope", pkg.scope === "user" ? "Current user only" : "System-wide"],
    ["Installed", pkg.installed_at !== null ? formatDate(pkg.installed_at) : null],
    [
      "Last sign of use",
      sign ? (
        <>
          {formatDate(sign.at)}: {signText(sign.from)}{" "}
          <span className="dim">(no sign would not mean it is unused)</span>
        </>
      ) : null,
    ],
    ["Why installed", REASON_LABELS[pkg.reason]],
    ["Kind", KIND_LABELS[pkg.kind]],
    ["Sandboxed", pkg.sandboxed ? "Yes" : "No"],
  ];
  return (
    <dl className="kv">
      {rows
        .filter(([, value]) => value !== null && value !== "")
        .map(([term, value, mono]) => (
          <Fragment key={term}>
            <dt>{term}</dt>
            <dd className={mono ? "mono" : undefined}>{value}</dd>
          </Fragment>
        ))}
    </dl>
  );
}
