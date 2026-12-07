import { platform, signal, Storage } from "nsh";
import { Rex, type Directory, type Entry, type Pane } from "rcp-native";

function context(link: string): Pane {
  const url = new URL(link);
  if (
    url.protocol !== "rcp-ui:" ||
    url.host !== "browse" ||
    (url.pathname && url.pathname !== "/") ||
    url.username ||
    url.password
  ) {
    throw new Error("无效的文件面板链接");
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

function join(directory: string, name: string) {
  const sep =
    directory.includes("\\") && !directory.startsWith("/") ? "\\" : "/";
  return directory.endsWith(sep) ? directory + name : directory + sep + name;
}

const message = (error: unknown) =>
  error instanceof Error ? error.message : String(error);
type Request = {
  pane: Pane;
  upload: boolean;
  directory: string;
  local: string;
  name: string;
  folder: boolean;
  existing: string;
};
export type Job = Request & {
  id: number;
  state: "等待中" | "传输中" | "已完成" | "失败";
  detail: string;
};

export function createPanel() {
  const pane = signal<Pane | null>(null);
  const directory = signal<Directory | null>(null);
  const selected = signal<Entry | null>(null);
  const loading = signal(false);
  const notice = signal("");
  const picking = signal(false);
  const downloads = signal(Rex.startDirectory(""));
  let initialHistory = true;
  void Storage.getItem("downloadDirectory")
    .then((saved) => {
      if (initialHistory) downloads.set(Rex.startDirectory(saved ?? ""));
    })
    .catch(() => {});
  const jobs = signal<Job[]>([]);
  const shortcutReady = signal(false);
  const enabling = signal(false);
  let generation = 0;
  let draining = false;
  let nextId = 1;
  let retryPath = "";

  async function load(target: Pane, path: string, connecting = false) {
    const revision = ++generation;
    retryPath = path;
    loading.set(true);
    selected.set(null);
    notice.set("");
    try {
      const snapshot = connecting
        ? await Rex.connect(target)
        : await Rex.list(target, path);
      if (generation === revision) directory.set(snapshot);
    } catch (error) {
      if (generation === revision) notice.set(message(error));
    } finally {
      if (generation === revision) loading.set(false);
    }
  }
  function open(link: string) {
    generation++;
    loading.set(false);
    directory.set(null);
    selected.set(null);
    pane.set(null);
    try {
      const target = context(link);
      pane.set(target);
      void load(target, "", true);
    } catch (error) {
      notice.set(message(error));
    }
  }
  function browse(path: string) {
    const target = pane();
    if (target) void load(target, path);
  }
  function retry() {
    const target = pane();
    if (target) void load(target, retryPath, !directory());
  }
  function updateJob(
    id: number,
    patch: Partial<Pick<Job, "state" | "detail">>,
  ) {
    jobs.update((items) =>
      items.map((job) => (job.id === id ? { ...job, ...patch } : job)),
    );
  }
  async function drain() {
    if (draining) return;
    draining = true;
    try {
      for (;;) {
        const job = jobs().find((item) => item.state === "等待中");
        if (!job) break;
        updateJob(job.id, { state: "传输中" });
        const timer = setInterval(() => {
          const detail = Rex.progress();
          if (
            detail &&
            detail !== jobs().find((item) => item.id === job.id)?.detail
          )
            updateJob(job.id, { detail });
        }, 240);
        try {
          await Rex.copy(
            job.pane,
            job.upload,
            job.local,
            job.directory,
            job.name,
            job.folder,
            job.existing,
          );
          updateJob(job.id, { state: "已完成", detail: Rex.progress() });
          if (
            job.upload &&
            pane() === job.pane &&
            directory()?.path === job.directory &&
            !loading()
          )
            browse(job.directory);
        } catch (error) {
          updateJob(job.id, { state: "失败", detail: message(error) });
        } finally {
          clearInterval(timer);
        }
      }
    } finally {
      draining = false;
    }
  }
  function enqueue(request: Request) {
    jobs.update((items) => [
      ...items,
      { ...request, id: nextId++, state: "等待中", detail: "" },
    ]);
    void drain();
  }
  async function pickTransfer(upload: boolean, folder: boolean) {
    const target = pane(),
      dir = directory(),
      entry = selected();
    if (!target || !dir || picking() || (!upload && !entry)) return;
    picking.set(true);
    const key = upload ? "uploadDirectory" : "downloadDirectory";
    try {
      const remembered = await Storage.getItem(key).catch(() => null);
      const start = remembered ?? "";
      if (!upload) {
        initialHistory = false;
        downloads.set(Rex.startDirectory(start));
      }
      const choice = await Rex.pick(
        upload,
        folder,
        upload ? "" : (entry?.name ?? ""),
        start,
      );
      if (!choice || choice.paths.length === 0) return;
      if (!upload) downloads.set(choice.directory);
      // Persist only confirmed choices. The copy can proceed even if preferences are read-only.
      await Storage.setItem(key, choice.directory).catch(() => {});
      for (const local of choice.paths) {
        const parts = local
          .split(platform.os === "windows" ? /[\\/]/ : "/")
          .filter(Boolean);
        const name = upload ? parts.pop() : entry?.name;
        if (name)
          enqueue({
            pane: target,
            upload,
            local,
            directory: dir.path,
            name,
            folder,
            existing: choice.existing,
          });
      }
    } catch (error) {
      notice.set(message(error));
    } finally {
      picking.set(false);
    }
  }
  async function enable() {
    enabling.set(true);
    try {
      await Rex.enableShortcut();
      shortcutReady.set(true);
      notice.set("");
    } catch (error) {
      notice.set(message(error));
    } finally {
      enabling.set(false);
    }
  }
  function enter(entry: Entry) {
    const dir = directory();
    if (dir && !entry.file) browse(join(dir.path, entry.name));
  }
  return {
    pane,
    directory,
    selected,
    loading,
    notice,
    downloads,
    jobs,
    shortcutReady,
    enabling,
    open,
    browse,
    retry,
    picking,
    upload: (folder: boolean) => pickTransfer(true, folder),
    download: () => pickTransfer(false, !selected()?.file),
    enable,
    enter,
    clearFinished: () =>
      jobs.update((items) =>
        items.filter((job) => job.state === "等待中" || job.state === "传输中"),
      ),
  };
}
