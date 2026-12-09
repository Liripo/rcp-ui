import { t } from "nsh/i18n";
import { cleanup, computed, platform, signal, Storage, type Modifiers } from "nsh";
import { Rex, type Directory, type Entry, type Pane } from "rcp-native";
import { createTransferQueue, errorMessage, pending, type TransferRequest } from "./transfers";

function context(link: string): Pane {
  const url = new URL(link);
  if (
    url.protocol !== "rcp-ui:" ||
    url.host !== "browse" ||
    (url.pathname && url.pathname !== "/") ||
    url.username ||
    url.password
  ) {
    throw new Error(t("panel.invalidLink"));
  }
  return {
    server: url.searchParams.get("server") ?? "",
    session: url.searchParams.get("session") ?? "",
    block: url.searchParams.get("block") ?? "",
  };
}

export function parentPath(path: string): string {
  const win = /^[a-z]:[\\/]/i.test(path) || path.startsWith("\\\\");
  if (!win)
    return path.slice(0, path.replace(/\/+$/, "").lastIndexOf("/")) || "/";
  const parts = path.replace(/\\/g, "/").replace(/\/+$/, "");
  const root = parts.startsWith("//")
    ? parts.split("/").slice(0, 4).join("/")
    : parts.slice(0, 2);
  return (
    parts.length <= root.length
      ? root + "/"
      : parts.slice(0, parts.lastIndexOf("/")) +
        (parts.lastIndexOf("/") === root.length ? "/" : "")
  ).replace(/\//g, "\\");
}

export function directorySegments(path: string): { name: string; path: string }[] {
  if (!path) return [];
  const parents: string[] = [];
  const seen = new Set<string>();
  const normalized = (value: string) => value.replaceAll("\\", "/").replace(/\/+$/, "");
  let current = path;
  while (current) {
    const parent = parentPath(current);
    const key = normalized(parent);
    if (key === normalized(current) || seen.has(key)) break;
    parents.push(parent);
    seen.add(key);
    current = parent;
  }
  return [...parents.reverse(), path].map((value, index) => ({
    name: index === 0 ? value : value.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || value,
    path: value,
  }));
}

export function childPath(directory: string, name: string) {
  const sep =
    directory.includes("\\") && !directory.startsWith("/") ? "\\" : "/";
  return directory.endsWith(sep) ? directory + name : directory + sep + name;
}

export function pathFromInput(input: string, current: string) {
  if (input === "~" || input.startsWith("~/") || input.startsWith("~\\"))
    return input;
  const windows = /^[a-z]:[\\/]/i.test(current) || current.startsWith("\\\\");
  if (!windows) return input.startsWith("/") ? input : childPath(current, input);
  if (/^[a-z]:[\\/]/i.test(input) || /^[\\/]{2}/.test(input))
    return input.replaceAll("/", "\\");
  if (/^[\\/]/.test(input))
    return childPath(directorySegments(current)[0]?.path ?? current, input.slice(1).replaceAll("/", "\\"));
  return childPath(current, input.replaceAll("/", "\\"));
}

type RenameTarget = { pane: Pane; directory: string; entry: Entry };
type RemoveTarget = { pane: Pane; directory: string; names: string[] };
type TerminalSync = "once" | "start" | "follow";
type ReopenRequest = { revision: number; again: boolean };

export function createPanel() {
  const pane = signal<Pane | null>(null);
  const directory = signal<Directory | null>(null);
  const searchQuery = signal("");
  const searchTerm = computed(() => searchQuery().trim().normalize("NFC").toLowerCase());
  const entries = computed(() => {
    const all = directory()?.entries ?? [];
    const term = searchTerm();
    return term ? all.filter(entry => entry.name.normalize("NFC").toLowerCase().includes(term)) : all;
  });
  const selection = signal<ReadonlySet<string>>(new Set());
  const selected = computed(() => {
    const names = selection();
    return entries().filter(entry => names.has(entry.name));
  });
  let selectionAnchor: string | null = null;
  const loading = signal(false);
  const refreshing = signal(false);
  const notice = signal("");
  const browseFailed = signal(false);
  const following = signal(false);
  const syncingTerminal = signal(false);
  const picking = signal(false);
  const renameTarget = signal<RenameTarget | null>(null);
  const renameName = signal("");
  const renameError = signal("");
  const renaming = signal(false);
  const removeTarget = signal<RemoveTarget | null>(null);
  const removing = signal(false);
  const terminalSyncReady = () => !!pane() && !!directory() && !loading() && !syncingTerminal() && !picking() && !renameTarget();
  const canSyncOnce = () => !following() && terminalSyncReady();
  const canToggleFollow = () => following() || terminalSyncReady();
  const downloads = signal(Rex.startDirectory(""));
  let initialHistory = true;
  void Storage.getItem("downloadDirectory")
    .then((saved) => {
      if (initialHistory) downloads.set(Rex.startDirectory(saved ?? ""));
    })
    .catch(() => {});
  const shortcut = signal<string | null | undefined>(undefined);
  const shortcutReadError = signal("");
  const shortcutConfigured = signal<boolean | undefined>(undefined);
  const enabling = signal(false);
  let shortcutRead = 0;
  void readShortcut();
  let generation = 0;
  let retryPath = "";
  let terminalPath = "";
  let terminalRequest = 0;
  let refreshAfterUpload = false;
  let reopening: ReopenRequest | undefined;
  const transfers = createTransferQueue(request => {
    if (pane() !== request.pane || directory()?.path !== request.directory) return;
    if (loading()) refreshAfterUpload = true;
    else void load(request.pane, request.directory);
  });

  function replaceSelection(entries: Entry[]) {
    selection.set(new Set(entries.map(entry => entry.name)));
    selectionAnchor = entries[0]?.name ?? null;
  }

  function search(value: string) {
    if (value === searchQuery()) return;
    replaceSelection([]);
    searchQuery.set(value);
  }

  function select(entry: Entry, modifiers?: Modifiers) {
    const toggle = platform.os === "macos" ? modifiers?.platform : modifiers?.control;
    if (modifiers?.shift) {
      const visible = entries();
      const start = visible.findIndex(item => item.name === selectionAnchor);
      const end = visible.findIndex(item => item.name === entry.name);
      if (start >= 0 && end >= 0) {
        const names = visible.slice(Math.min(start, end), Math.max(start, end) + 1).map(item => item.name);
        selection.set(new Set(toggle ? [...selection(), ...names] : names));
        return;
      }
    }
    if (toggle) {
      const next = new Set(selection());
      if (next.has(entry.name)) next.delete(entry.name);
      else next.add(entry.name);
      selection.set(next);
      selectionAnchor = entry.name;
      return;
    }
    replaceSelection([entry]);
  }

  async function readShortcut() {
    const revision = ++shortcutRead;
    shortcutConfigured.set(undefined);
    try {
      const current = await Rex.currentShortcut();
      if (revision !== shortcutRead) return;
      shortcut.set(current.key ?? null);
      shortcutConfigured.set(current.configured);
      shortcutReadError.set(current.updateError ?? "");
    } catch (error) {
      if (revision === shortcutRead) shortcutReadError.set(errorMessage(error));
    }
  }

  function closedTerminal(error: unknown, target: Pane) {
    if (pane() !== target || !/(?:^|\n)(?:Error:\s*)?(?:block|session) target "[^"\r\n]+" not found\b/i.test(errorMessage(error))) return false;
    pane.set(null);
    following.set(false);
    refreshAfterUpload = false;
    terminalRequest++;
    syncingTerminal.set(false);
    notice.set(t("panel.terminalClosed"));
    browseFailed.set(false);
    return true;
  }

  async function load(target: Pane, path: string, options?: {
    from?: "open" | "terminal";
    isCurrent?: () => boolean;
    background?: boolean;
  }) {
    const revision = ++generation;
    const currentPath = directory()?.path;
    const retainedPath = options?.from === "terminal" || currentPath === path ? currentPath : undefined;
    retryPath = path;
    refreshing.set(!options?.background && retainedPath !== undefined);
    loading.set(!options?.background);
    notice.set("");
    browseFailed.set(false);
    try {
      const snapshot = options?.from === "open"
        ? await Rex.connect(target)
        : await Rex.list(target, path);
      if (generation !== revision || options?.isCurrent?.() === false) return false;
      if (options?.from) terminalPath = snapshot.path;
      if (directory()?.path === snapshot.path) {
        const old = selection();
        const retained = snapshot.entries.filter(item => old.has(item.name));
        selection.set(new Set(retained.map(item => item.name)));
        if (!snapshot.entries.some(item => item.name === selectionAnchor)) {
          selectionAnchor = retained[0]?.name ?? null;
        }
      } else {
        searchQuery.set("");
        replaceSelection([]);
      }
      directory.set(snapshot);
      return true;
    } catch (error) {
      if (generation === revision && options?.isCurrent?.() !== false) {
        if (!closedTerminal(error, target)) {
          notice.set(errorMessage(error));
          browseFailed.set(true);
        }
      }
      return false;
    } finally {
      if (generation === revision) {
        loading.set(false);
        refreshing.set(false);
        if (refreshAfterUpload) {
          refreshAfterUpload = false;
          const currentPath = directory()?.path;
          if (currentPath && currentPath === (retainedPath ?? path) && !browseFailed())
            void load(target, currentPath);
        }
      }
    }
  }

  async function syncTerminal(mode: TerminalSync) {
    const target = pane();
    if (!target || !terminalSyncReady()) return;
    const revision = ++terminalRequest;
    const directoryRevision = generation;
    const manual = mode === "once";
    const isCurrent = () => terminalRequest === revision && target === pane() && (manual || following());
    syncingTerminal.set(true);
    try {
      const path = await Rex.terminalDirectory(target);
      if (!isCurrent() || generation !== directoryRevision) return;
      const changed = terminalPath !== path;
      terminalPath = path;
      if ((mode !== "follow" || changed) && directory()?.path !== path) {
        await load(target, path, manual ? { from: "terminal", isCurrent } : { isCurrent });
      } else if (mode !== "follow" && !browseFailed()) notice.set("");
    } catch (error) {
      if (isCurrent() && generation === directoryRevision) {
        if (closedTerminal(error, target)) return;
        if (manual) reportError(error);
        else {
          following.set(false);
          reportError(t("panel.followError", { detail: errorMessage(error) }));
        }
      }
    } finally {
      if (terminalRequest === revision) syncingTerminal.set(false);
    }
  }

  const followTimer = setInterval(() => {
    if (following()) void syncTerminal("follow");
  }, 1500);
  cleanup(() => clearInterval(followTimer));

  function syncOnce() {
    if (canSyncOnce()) void syncTerminal("once");
  }

  function toggleFollow() {
    if (!canToggleFollow()) return;
    if (following()) {
      terminalRequest++;
      syncingTerminal.set(false);
      following.set(false);
    } else {
      following.set(true);
      void syncTerminal("start");
    }
  }

  async function refreshReopenedPane(target: Pane, request: ReopenRequest) {
    const path = target.server ? await Rex.terminalDirectory(target).catch(error => {
      if (reopening === request && generation === request.revision) closedTerminal(error, target);
      return "";
    }) : "";
    if (reopening !== request || generation !== request.revision || pane() !== target) return;
    const work = load(target, path, {
      from: "terminal",
      background: path !== "" && path === directory()?.path,
    });
    request.revision = generation;
    await work;
  }

  function reopen(target: Pane) {
    if (reopening?.revision === generation) {
      reopening.again = true;
      return;
    }
    terminalRequest++;
    syncingTerminal.set(false);
    const request = { revision: generation, again: false };
    reopening = request;
    void refreshReopenedPane(target, request).finally(() => {
      if (reopening !== request) return;
      reopening = undefined;
      if (request.again && generation === request.revision && pane() === target) reopen(target);
    });
  }

  function open(link: string) {
    let target: Pane | null = null;
    let problem = "";
    try {
      target = context(link);
    } catch (error) {
      problem = errorMessage(error);
    }

    const current = pane();
    if (target && current && current.server === target.server
        && current.session === target.session && current.block === target.block) {
      if (directory()) {
        reopen(current);
        return;
      }
      if (loading()) return;
    }

    reopening = undefined;
    terminalRequest++;
    terminalPath = "";
    syncingTerminal.set(false);
    refreshAfterUpload = false;
    generation++;
    directory.set(null);
    searchQuery.set("");
    replaceSelection([]);
    pane.set(target);
    if (target) void load(target, "", { from: "open" });
    else {
      loading.set(false);
      refreshing.set(false);
      browseFailed.set(false);
      notice.set(problem);
    }
  }
  function browse(path: string) {
    const target = pane();
    if (target) void load(target, path);
  }
  async function jump(input: string, base: string) {
    const target = pane();
    if (!target || !directory() || loading() || !input) return false;
    return load(target, pathFromInput(input, base));
  }
  function retry() {
    const target = pane();
    if (!target) return;
    if (!directory()) void load(target, retryPath, { from: "open" });
    else if (!retryPath) void load(target, "", { from: "terminal" });
    else void load(target, retryPath);
  }
  async function pickTransfer(upload: boolean, folder: boolean, entries: Entry[] = []) {
    const target = pane(),
      dir = directory();
    if (!target || !dir || loading() || picking() || (!upload && !entries.length)) return;
    picking.set(true);
    const key = upload ? "uploadDirectory" : "downloadDirectory";
    try {
      const remembered = await Storage.getItem(key).catch(() => null);
      const start = remembered ?? "";
      if (!upload) {
        initialHistory = false;
        downloads.set(Rex.startDirectory(start));
      }
      const base = { pane: target, directory: dir.path, upload, existing: "" };
      if (entries.length > 1) {
        const choice = await Rex.pickBatchDownloads(entries.map(entry => entry.name), start);
        if (!choice) return;
        const byName = new Map(entries.map(entry => [entry.name, entry]));
        await remember(choice.directory, key);
        transfers.enqueue(choice.items.flatMap(item => {
          const entry = byName.get(item.name);
          if (!entry) return [];
          const request: TransferRequest = {
            ...base, name: entry.name, folder: !entry.file, local: item.path ?? "",
          };
          return [{ request, skip: item.path ? undefined : item.detail }];
        }));
        return;
      }
      const entry = entries[0];
      const choice = await Rex.pick(
        upload,
        folder,
        upload ? "" : (entry?.name ?? ""),
        start,
      );
      if (!choice || choice.paths.length === 0) return;
      await remember(choice.directory, key);
      transfers.enqueue(choice.paths.flatMap(local => {
        const parts = local
          .split(platform.os === "windows" ? /[\\/]/ : "/")
          .filter(Boolean);
        const name = upload ? parts.pop() : entry?.name;
        return name ? [{ request: { ...base, local, name, folder, existing: choice.existing } }] : [];
      }));
    } catch (error) {
      notice.set(errorMessage(error));
      browseFailed.set(false);
    } finally {
      picking.set(false);
    }
  }

  async function remember(path: string, key: string) {
    if (key === "downloadDirectory") downloads.set(path);
    await Storage.setItem(key, path).catch(() => {});
  }

  async function dropUploads(uris: string[]) {
    const target = pane(), dir = directory();
    if (!target || !dir || loading() || picking()) return;
    try {
      const items = await Rex.droppedUploads(uris);
      if (!items.length) throw new Error(t("panel.dropReadError"));
      transfers.enqueue(items.map(item => ({
        request: {
          pane: target, directory: dir.path, upload: true, existing: "",
          name: item.name, folder: item.folder, local: item.path ?? "",
        },
        skip: item.path ? undefined : item.detail,
      })));
    } catch (error) {
      notice.set(errorMessage(error));
      browseFailed.set(false);
    }
  }
  async function saveShortcut(key?: string) {
    if (enabling()) return;
    enabling.set(true);
    try {
      if (key === undefined) {
        await Rex.enableShortcut();
      } else {
        shortcut.set(await Rex.setShortcut(key));
      }
      await readShortcut();
    } finally {
      enabling.set(false);
    }
  }
  function enter(entry: Entry) {
    const dir = directory();
    if (dir && !entry.file) browse(childPath(dir.path, entry.name));
  }
  function reportError(error: unknown) {
    notice.set(errorMessage(error));
    browseFailed.set(false);
  }
  function beginRename(entry: Entry) {
    const target = pane(), dir = directory();
    if (!target || !dir || renaming() || picking()) return;
    renameTarget.set({pane: target, directory: dir.path, entry});
    renameName.set(entry.name);
    renameError.set("");
  }
  function cancelRename() {
    if (!renaming()) renameTarget.set(null);
  }
  async function confirmRename() {
    const target = renameTarget(), name = renameName();
    if (!target || renaming()) return;
    if (!name || name === "." || name === ".." || /[/\\\x00-\x1f]/.test(name)) {
      renameError.set(t("panel.invalidName"));
      return;
    }
    if (name === target.entry.name) { cancelRename(); return; }
    renaming.set(true);
    renameError.set("");
    try {
      await Rex.rename(target.pane, target.directory, target.entry.name, name);
      renameTarget.set(null);
      if (pane() === target.pane && directory()?.path === target.directory) {
        await load(target.pane, target.directory);
        if (pane() === target.pane && directory()?.path === target.directory)
          replaceSelection(entries().filter(entry => entry.name === name));
      }
    } catch (error) {
      renameError.set(errorMessage(error));
    } finally {
      renaming.set(false);
    }
  }

  function canRemove() {
    return !!pane() && !!directory() && selected().length > 0 && !loading() && !picking()
      && !renameTarget() && !removing() && !transfers.jobs().some(pending);
  }

  function beginRemove() {
    const target = pane(), current = directory();
    if (!target || !current || !canRemove()) return;
    removeTarget.set({ pane: target, directory: current.path, names: selected().map(entry => entry.name) });
  }

  function cancelRemove() {
    if (!removing()) removeTarget.set(null);
  }

  async function confirmRemove() {
    const target = removeTarget();
    if (!target || removing()) return;
    const stillHere = () => pane() === target.pane && directory()?.path === target.directory;
    if (!stillHere() || loading() || transfers.jobs().some(pending)) {
      removeTarget.set(null);
      reportError(t("panel.deleteSelectionChanged"));
      return;
    }
    removing.set(true);
    let problem = "";
    try {
      const failures = await Rex.removeEntries(target.pane, target.directory, target.names);
      if (failures.length) problem = [t("panel.deleteError", { count: failures.length }), ...failures].join("\n");
    } catch (error) {
      problem = errorMessage(error);
    } finally {
      if (stillHere()) {
        await load(target.pane, target.directory);
        if (problem && stillHere()) reportError(problem);
      }
      removeTarget.set(null);
      removing.set(false);
    }
  }
  return {
    pane,
    directory,
    entries,
    searchQuery,
    searching: () => !!searchTerm(),
    search,
    selected,
    isSelected: (name: string) => selection().has(name),
    select,
    selectAll: () => replaceSelection(entries()),
    clearSelection: () => replaceSelection([]),
    loading,
    refreshing,
    notice,
    reportError,
    browseFailed,
    following,
    canToggleFollow,
    toggleFollow,
    canSyncOnce,
    syncOnce,
    downloads,
    transfers,
    shortcut,
    shortcutReadError,
    shortcutConfigured,
    readShortcut,
    enabling,
    saveShortcut,
    open,
    browse,
    jump,
    retry,
    picking,
    renameTarget,
    renameName,
    renameError,
    renaming,
    beginRename,
    cancelRename,
    confirmRename,
    removeTarget,
    removing,
    canRemove,
    beginRemove,
    cancelRemove,
    confirmRemove,
    upload: (folder: boolean) => pickTransfer(true, folder),
    dropUploads,
    download: (entry?: Entry) => {
      const entries = entry && !selection().has(entry.name) ? [entry] : selected();
      return pickTransfer(false, !entries[0]?.file, entries);
    },
    enter,
  };
}
