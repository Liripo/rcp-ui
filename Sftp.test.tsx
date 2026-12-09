import { expect, open as openApp, test, type App, type OpenOptions } from "nsh/test";
import type { CopyResult, Entry, Pane, Rex } from "rcp-native";
import { pathFromInput } from "./src/panel";

const open = (entry: string, options?: OpenOptions) => openApp(entry, {
  locale: "zh-CN",
  ...options,
  modules: {
    ...options?.modules,
    "rcp-native": {
      "Rex.copyBatch": null,
      "Rex.currentShortcut": { key: "ctrl+shift+j", configured: false },
      "Rex.activateMainWindow": async () => true,
      ...options?.modules?.["rcp-native"],
    },
  },
});

const url = "rcp-ui://browse?server=lab&session=test&block=test";
const batchConflictScope = "label:应用于本批其余同名项";
const file = (name: string) => ({ name, file: true, symlink: false, size: 8 });
const folder = (name: string) => ({ name, file: false, symlink: false, size: null });
const listing = (path: string, entries: Entry[] = [file("sample.txt")]) => ({ path, entries, truncated: false });
type BatchCall = Parameters<typeof Rex.copyBatch>;

function batchTransferArgs([, , upload, directory, items, policy]: BatchCall) {
  return [upload, directory, items.map(({ local, name }) => ({ local, name })), policy];
}

test("路径输入区分 POSIX、Windows 和主目录", () => {
  expect(pathFromInput("../notes", "/work/guide")).toBe("/work/guide/../notes");
  expect(pathFromInput("~/notes", "/work")).toBe("~/notes");
  expect(pathFromInput("E:/assets", "D:\\work")).toBe("E:\\assets");
  expect(pathFromInput("\\notes", "D:\\work")).toBe("D:\\notes");
  expect(pathFromInput("notes", "\\\\host\\share\\work")).toBe("\\\\host\\share\\work\\notes");
});

test("终端目录没变时单次同步不刷新列表", async () => {
  const visits: string[] = [];
  const app = await open("./App.tsx", {
    platform: "windows",
    urlScheme: url,
    modules: { "rcp-native": {
      "Rex.connect": listing("/work"),
      "Rex.terminalDirectory": "/work",
      "Rex.list": (_pane: unknown, path: string) => {
        visits.push(path);
        return listing("/work", [file("refreshed.txt")]);
      },
    } },
  });
  await app.waitFor("sample.txt");
  await app.press("sample.txt");
  await app.press("同步一次");
  expect(visits).toEqual([]);
  await app.waitFor("1 项 · 已选 1 项");
  await app.press("label:刷新目录");
  await app.waitFor("refreshed.txt");
  expect(visits).toEqual(["/work"]);
});

test("同一面板连续唤起时合并等待中的终端刷新", async () => {
  const visits: string[] = [];
  const app = await open("./App.tsx", {
    platform: "macos",
    clock: {},
    urlScheme: url,
    modules: { "rcp-native": {
      "Rex.isDevelopment": true,
      "Rex.developmentLink": url,
      "Rex.connect": listing("/work"),
      "Rex.terminalDirectory": () => "/work",
      "Rex.list": async (_pane: unknown, path: string) => {
        visits.push(path);
        if (visits.length === 1) {
          await new Promise<void>(resolve => setTimeout(resolve, 200));
          return listing(path, [file("intermediate.txt")]);
        }
        return listing(path, [file("latest.txt")]);
      },
    } },
  });
  await app.wait(150);
  await app.waitFor("latest.txt", { timeout: 35 });
  expect(visits).toEqual(["/work", "/work"]);
});

test("开发窗口收起后由开发收件箱重新唤起", async () => {
  const app = await open("./App.tsx", {
    platform: "macos",
    clock: {},
    storage: { closeBehavior: "tray" },
    modules: { "rcp-native": {
      "Rex.isDevelopment": true,
      "Rex.developmentLink": url,
      "Rex.connect": listing("/work", [file("development.txt")]),
    } },
  });
  const main = app.window("main");
  expect(main.state()?.visible).toBe(true);
  expect(app.shows("development.txt")).toBe(false);
  await main.pressClose();
  expect(main.state()?.visible).toBe(false);
  await app.wait(50);
  expect(main.state()?.visible).toBe(true);
  await app.waitFor("development.txt");
});

test("再次唤起同一远端目录时后台刷新，终端换目录时会跟过去", async () => {
  const visits: string[] = [];
  let terminal = "/work";
  let markRefreshStarted = () => {};
  const refreshStarted = new Promise<void>(resolve => { markRefreshStarted = resolve; });
  const app = await open("./App.tsx", {
    platform: "macos",
    urlScheme: url,
    modules: { "rcp-native": {
      "Rex.connect": listing("/work"),
      "Rex.terminalDirectory": () => terminal,
      "Rex.list": async (_pane: unknown, path: string) => {
        visits.push(path);
        if (path !== "/work") return listing(path, [file("other.txt")]);
        markRefreshStarted();
        await new Promise<void>(resolve => setTimeout(resolve, 500));
        return listing(path, [file("sample.txt"), file("new.txt")]);
      },
    } },
  });
  await app.waitFor("sample.txt");
  const reopen = app.openWithUrl(url);
  await refreshStarted;
  expect(app.shows("new.txt")).toBe(false);
  expect(app.enabled("label:sample.txt")).toBe(true);
  await app.press("label:sample.txt");
  await reopen;
  await app.waitFor("new.txt");
  await app.waitFor("2 项 · 已选 1 项");
  terminal = "/other";
  await app.openWithUrl(url);
  await app.waitFor("other.txt");
  expect(visits).toEqual(["/work", "/other"]);
});

test("源终端关闭后保留列表、停止操作，并可从新终端重新关联", async () => {
  let reads = 0;
  const app = await open("./App.tsx", {
    platform: "windows", clock: {}, urlScheme: url,
    modules: { "rcp-native": {
      "Rex.connect": (pane: Pane) => listing(pane.block === "next" ? "/next" : "/work"),
      "Rex.terminalDirectory": () => {
        reads++;
        throw new Error('Error: block target "test" not found');
      },
    } },
  });
  await app.waitFor("sample.txt");
  await app.press("持续跟随");
  expect(app.shows("原 Rex 终端已关闭。请在新的终端面板按快捷键重新关联。")).toBe(true);
  expect(app.shows("sample.txt")).toBe(true);
  expect(app.enabled("同步一次")).toBe(false);
  expect(app.enabled("持续跟随")).toBe(false);
  expect(app.enabled("label:刷新目录")).toBe(false);
  expect(app.texts().some(text => text.includes("block target"))).toBe(false);
  await app.wait(5000);
  expect(reads).toBe(1);
  await app.openWithUrl("rcp-ui://browse?server=lab&session=test&block=next");
  await app.waitFor("label:展开 /next 的子目录");
  expect(app.enabled("同步一次")).toBe(true);
  expect(app.shows("原 Rex 终端已关闭。请在新的终端面板按快捷键重新关联。")).toBe(false);
});

test("刷新时发现源终端关闭，不重复重试旧窗口", async () => {
  const app = await open("./App.tsx", {
    platform: "windows", urlScheme: url,
    modules: { "rcp-native": {
      "Rex.connect": listing("/work"),
      "Rex.list": () => { throw new Error('Error: session target "test" not found'); },
    } },
  });
  await app.waitFor("sample.txt");
  await app.press("label:刷新目录");
  await app.waitFor("原 Rex 终端已关闭。请在新的终端面板按快捷键重新关联。");
  expect(app.shows("sample.txt")).toBe(true);
  expect(app.shows("重试")).toBe(false);
  expect(app.enabled("上传")).toBe(false);
  expect(app.enabled("label:刷新目录")).toBe(false);
});

test("快捷键再次唤起时发现源终端关闭，保留列表并停止刷新", async () => {
  let listCalls = 0;
  const app = await open("./App.tsx", {
    platform: "macos", urlScheme: url,
    modules: { "rcp-native": {
      "Rex.connect": listing("/work"),
      "Rex.terminalDirectory": () => { throw new Error('Error: block target "test" not found'); },
      "Rex.list": () => { listCalls++; return listing("/other"); },
    } },
  });
  await app.waitFor("sample.txt");
  await app.openWithUrl(url);
  await app.waitFor("原 Rex 终端已关闭。请在新的终端面板按快捷键重新关联。");
  expect(app.shows("sample.txt")).toBe(true);
  expect(app.enabled("label:刷新目录")).toBe(false);
  expect(listCalls).toBe(0);
});

test("普通目录或连接错误不会解除终端关联", async () => {
  const app = await open("./App.tsx", {
    platform: "windows", urlScheme: url,
    modules: { "rcp-native": {
      "Rex.connect": listing("/work"),
      "Rex.list": () => { throw new Error('File "notes.txt" not found'); },
      "Rex.terminalDirectory": "/work",
    } },
  });
  await app.waitFor("sample.txt");
  await app.press("label:刷新目录");
  await app.waitFor('File "notes.txt" not found');
  expect(app.shows("重试")).toBe(true);
  expect(app.enabled("同步一次")).toBe(true);
});

test("路径输入、单次终端同步与持续跟随分别工作", async () => {
  const visits: string[] = [];
  let terminalPath = "/terminal";
  let terminalReads = 0;
  const app = await open("./App.tsx", {
    platform: "windows",
    width: 332,
    height: 440,
    clock: {},
    urlScheme: url,
    modules: { "rcp-native": {
      "Rex.connect": listing("/work"),
      "Rex.list": (_pane: unknown, path: string) => {
        visits.push(path);
        return listing(path, [file(path === "/logs" ? "logs.txt" : "terminal.txt")]);
      },
      "Rex.terminalDirectory": () => {
        terminalReads++;
        return terminalPath;
      },
    } },
  });
  await app.waitFor("sample.txt");
  await app.keyboard.press("ctrl+l");
  await app.waitFor("label:目录路径");
  expect(app.shows("label:复制路径栏内容")).toBe(false);
  await app.paste("label:目录路径", { text: "/discarded" });
  await app.press("sample.txt");
  await app.waitFor("label:目录路径", { state: "gone" });
  await app.waitFor("1 项 · 已选 1 项");
  expect(visits).toEqual([]);
  await app.keyboard.press("ctrl+l");
  await app.waitFor("label:目录路径");
  await app.keyboard.press("escape");
  await app.waitFor("label:目录路径", { state: "gone" });
  await app.keyboard.press("ctrl+l");
  await app.waitFor("label:目录路径");
  await app.paste("label:目录路径", { text: "/logs" });
  await app.submit("label:目录路径");
  await app.waitFor("logs.txt");
  await app.press("同步一次");
  await app.waitFor("terminal.txt");
  expect(terminalReads).toBe(1);
  terminalPath = "/terminal/next";
  await app.wait(1800);
  expect(visits).toEqual(["/logs", "/terminal"]);
  await app.press("持续跟随");
  await app.waitFor("停止跟随");
  await app.waitFor("label:展开 /terminal/next 的子目录");
  expect(app.enabled("同步一次")).toBe(false);
  terminalPath = "/terminal/new";
  await app.waitFor("label:展开 /terminal/new 的子目录");
  await app.press("停止跟随");
  expect(app.enabled("同步一次")).toBe(true);
  terminalPath = "/terminal/another";
  await app.wait(1800);
  expect(visits).toEqual(["/logs", "/terminal", "/terminal/next", "/terminal/new"]);
});

test("持续跟随查询期间禁用单次同步，停止后可立即同步", async () => {
  const visits: string[] = [];
  let terminalReads = 0;
  let finishPoll = (_path: string) => {};
  const poll = new Promise<string>(resolve => { finishPoll = resolve; });
  const app = await open("./App.tsx", {
    platform: "windows",
    urlScheme: url,
    modules: { "rcp-native": {
      "Rex.connect": listing("/work"),
      "Rex.list": (_pane: unknown, path: string) => {
        visits.push(path);
        return listing(path, [file(`${path.slice(1)}.txt`)]);
      },
      "Rex.terminalDirectory": () => {
        terminalReads++;
        return terminalReads === 1 ? poll : "/latest";
      },
    } },
  });
  await app.waitFor("sample.txt");
  const start = app.press("持续跟随");
  let stop: Promise<void>;
  let sync: Promise<void>;
  try {
    await app.waitUntil(() => app.texts().includes("停止跟随"));
    expect(app.enabled("同步一次")).toBe(false);
    expect(terminalReads).toBe(1);
    stop = app.press("停止跟随");
    await app.waitUntil(() => app.enabled("同步一次"));
    sync = app.press("同步一次");
    await app.waitUntil(() => app.texts().includes("latest.txt"));
  } finally {
    finishPoll("/followed");
    await start;
  }
  await stop;
  await sync;
  await app.waitFor("latest.txt");
  await app.waitFor("持续跟随");
  expect(terminalReads).toBe(2);
  expect(visits).toEqual(["/latest"]);
});

test("目录搜索即时匹配名称，多选只包含显示的结果", async () => {
  const app = await open("./App.tsx", {
    platform: "windows",
    width: 332,
    height: 440,
    urlScheme: url,
    modules: { "rcp-native": {
      "Rex.connect": { ...listing("/work", [folder("report-archive"), file("notes.txt"), file("Quarterly Report.TXT")]), truncated: true },
    } },
  });
  await app.waitFor("notes.txt");
  await app.press("notes.txt");
  await app.keyboard.press("ctrl+f");
  await app.waitFor("label:搜索文件名");
  await app.type("label:搜索文件名", "REPORT");
  await app.waitFor("匹配 2 项 · 仅搜索已载入的项目");
  await app.waitFor("notes.txt", { state: "gone" });
  await app.press("report-archive");
  await app.keyboard.press("ctrl+a");
  await app.waitFor("匹配 2 项 · 已选 2 项 · 仅搜索已载入的项目");
  await app.clear("label:搜索文件名");
  await app.type("label:搜索文件名", "missing");
  await app.waitFor("没有匹配的文件或文件夹");
  await app.keyboard.press("Escape");
  await app.waitFor("label:搜索文件名", { state: "gone" });
  await app.waitFor("notes.txt");
  await app.press("label:搜索当前目录");
  await app.waitFor("label:搜索文件名");
});

test("全选后右键批量下载只选一次目录并保留无效项的跳过记录", async () => {
  const picked: string[][] = [];
  const copied: unknown[][] = [];
  const app = await open("./App.tsx", {
    platform: "windows",
    urlScheme: url,
    modules: { "rcp-native": {
      "Rex.connect": listing("/work", [folder("notes"), file("sample.txt")]),
      "Rex.pickBatchDownloads": (names: string[]) => {
        picked.push(names);
        return { directory: "C:\\Downloads", items: [
          { name: "notes", path: "C:\\Downloads\\notes", detail: "" },
          { name: "sample.txt", path: null, detail: "本地已有同名项" },
        ] };
      },
      "Rex.copy": (...args: unknown[]) => {
        copied.push(args);
        return { state: "completed", detail: "8 B / 8 B" };
      },
    } },
  });
  await app.press("sample.txt");
  await app.keyboard.press("ctrl+a");
  await app.waitFor("2 项 · 已选 2 项");
  await app.rightClick("notes");
  await app.press("id:download-entry");
  await app.waitFor("已跳过");
  await app.waitFor("已完成");
  expect(picked).toEqual([["notes", "sample.txt"]]);
  expect(copied.map(args => args.slice(2))).toEqual([[false, "C:\\Downloads\\notes", "/work", "notes", true, "", "ask"]]);
});

test("合并上传保留逐项状态，重试只上传失败的文件", async () => {
  const batchCalls: BatchCall[] = [];
  const singleCalls: unknown[][] = [];
  const items = ["first.txt", "second.txt", "third.txt"].map(name => ({ name, local: `/tmp/${name}` }));
  const app = await open("./App.tsx", {
    platform: "macos",
    height: 540,
    urlScheme: "rcp-ui://browse?session=test&block=test",
    modules: { "rcp-native": {
      "Rex.connect": listing("/work"),
      "Rex.list": listing("/work"),
      "Rex.droppedUploads": items.map(({ name, local }) => ({ name, path: local, folder: false, detail: "" })),
      "Rex.copyBatch": (...args: BatchCall) => {
        batchCalls.push(args);
        return [
          { state: "completed", detail: "第一项完成" },
          { state: "failed", detail: "无法写入第二项" },
          { state: "completed", detail: "第三项完成" },
        ];
      },
      "Rex.copy": (...args: unknown[]) => {
        singleCalls.push(args);
        return { state: "completed", detail: "第二项重试完成" };
      },
    } },
  });
  await app.waitFor("sample.txt");
  await app.dropFiles("id:file-list", items.map(({ local }) => `file://${local}`));
  await app.waitFor("第一项完成");
  await app.waitFor("第三项完成");
  await app.waitFor("无法写入第二项");
  expect(batchCalls.map(batchTransferArgs)).toEqual([[true, "/work", items, "ask"]]);
  expect(singleCalls).toEqual([]);

  await app.press("label:重试传输 second.txt");
  await app.waitFor("第二项重试完成");
  await app.waitFor("label:重试传输 second.txt", { state: "gone" });
  expect(batchCalls.length).toBe(1);
  expect(singleCalls.map(args => args.slice(2))).toEqual([[true, "/tmp/second.txt", "/work", "second.txt", false, "", "ask"]]);
});

test("合并下载遇到同名项时等待选择，再处理剩余文件", async () => {
  const batchCalls: BatchCall[] = [];
  const singleCalls: unknown[][] = [];
  const items = ["first.txt", "second.txt", "third.txt"].map(name => ({ name, local: `/tmp/downloads/${name}` }));
  const app = await open("./App.tsx", {
    platform: "macos",
    height: 540,
    urlScheme: url,
    modules: { "rcp-native": {
      "Rex.connect": listing("/work", items.map(({ name }) => file(name))),
      "Rex.pickBatchDownloads": { directory: "/tmp/downloads", items: items.map(({ name, local }) => ({ name, path: local, detail: "" })) },
      "Rex.copyBatch": (...args: BatchCall) => {
        batchCalls.push(args);
        return [
          { state: "completed", detail: "第一项已保存" },
          { state: "conflict", overwrite: true, detail: "目标已存在同名项" },
        ];
      },
      "Rex.copy": (...args: unknown[]) => {
        singleCalls.push(args);
        return { state: "completed", detail: "第三项已保存" };
      },
    } },
  });
  await app.press("label:first.txt");
  await app.keyboard.press("cmd+a");
  await app.press("下载");
  await app.waitFor("label:同名冲突");
  expect(singleCalls).toEqual([]);
  expect(app.accessibility(batchConflictScope)?.checked).toBe("false");
  await app.press("跳过");
  await app.waitFor("第一项已保存");
  await app.waitFor("已跳过");
  await app.waitFor("第三项已保存");
  expect(batchCalls.map(batchTransferArgs)).toEqual([[false, "/work", items, "ask"]]);
  expect(singleCalls.map(args => args.slice(2))).toEqual([[false, "/tmp/downloads/third.txt", "/work", "third.txt", false, "", "ask"]]);
});

test("跳过本批同名项只影响当前批次，并保留可下载的文件", async () => {
  const items = ["first.txt", "second.txt", "third.txt"].map(name => ({ name, local: `/tmp/downloads/${name}` }));
  const conflict = { state: "conflict", overwrite: false, detail: "目标已存在同名项" };
  const batchCalls: BatchCall[] = [];
  const singlePolicies: string[] = [];
  const app = await open("./App.tsx", {
    platform: "macos",
    height: 540,
    urlScheme: url,
    modules: { "rcp-native": {
      "Rex.connect": listing("/work", items.map(({ name }) => file(name))),
      "Rex.pickBatchDownloads": {
        directory: "/tmp/downloads", items: items.map(({ name, local }) => ({ name, path: local, detail: "" })),
      },
      "Rex.pick": { directory: "/tmp/downloads", paths: ["/tmp/downloads/first.txt"], existing: "" },
      "Rex.copyBatch": (...args: BatchCall) => {
        batchCalls.push(args);
        if (args[5] === "ask") return [conflict];
        return [{ state: "skipped", detail: "第二项与目标重名" }, { state: "completed", detail: "第三项已保存" }];
      },
      "Rex.copy": (...args: Parameters<typeof Rex.copy>) => {
        singlePolicies.push(args[8]);
        return args[8] === "ask" ? conflict : { state: "skipped", detail: "目标已存在同名项" };
      },
    } },
  });
  await app.press("label:first.txt");
  await app.keyboard.press("cmd+a");
  await app.press("下载");
  await app.waitFor(batchConflictScope);
  expect(app.accessibility(batchConflictScope)?.checked).toBe("false");
  await app.press(batchConflictScope);
  await app.press("跳过");
  await app.waitFor("第三项已保存");
  expect(app.count("text:已跳过")).toBe(2);
  expect(singlePolicies).toEqual([]);
  expect(batchCalls.map(batchTransferArgs)).toEqual([
    [false, "/work", items, "ask"],
    [false, "/work", items.slice(1), "skip"],
  ]);

  await app.press("label:first.txt");
  await app.press("下载");
  await app.waitFor("label:同名冲突");
  expect(app.shows(batchConflictScope)).toBe(false);
  expect(singlePolicies).toEqual(["ask"]);
  await app.press("跳过");
});

test("合并下载进行时可取消单个文件，其他文件继续完成", async () => {
  const items = ["first.txt", "second.txt", "third.txt"].map(name => ({ name, local: `/tmp/downloads/${name}` }));
  const cancelled: number[] = [];
  let secondId = 0;
  let finishBatch = (_results: (CopyResult | null)[]) => {};
  const copyBatch = new Promise<(CopyResult | null)[]>(resolve => { finishBatch = resolve; });
  const app = await open("./App.tsx", {
    platform: "macos",
    height: 540,
    urlScheme: url,
    modules: { "rcp-native": {
      "Rex.connect": listing("/work", items.map(({ name }) => file(name))),
      "Rex.pickBatchDownloads": { directory: "/tmp/downloads", items: items.map(({ name, local }) => ({ name, path: local, detail: "" })) },
      "Rex.copyBatch": (...args: BatchCall) => {
        secondId = args[4].find(entry => entry.name === "second.txt")?.id ?? 0;
        return copyBatch;
      },
      "Rex.cancelTransfer": (id: number) => {
        cancelled.push(id);
        return id !== 0 && id === secondId;
      },
      "Rex.copy": () => { throw new Error("不应逐项重传"); },
    } },
  });
  await app.press("label:first.txt");
  await app.keyboard.press("cmd+a");
  const download = app.press("下载");
  let cancel: Promise<void> | undefined;
  try {
    await app.waitUntil(() => secondId > 0);
    cancel = app.press("label:取消传输 second.txt");
    await app.waitFor("已取消");
    expect(cancelled).toEqual([secondId]);
  } finally {
    finishBatch([
      { state: "completed", detail: "第一项已保存", overwrite: false, destination: null },
      null,
      { state: "completed", detail: "第三项已保存", overwrite: false, destination: null },
    ]);
    await download;
    await cancel;
  }
  await app.waitFor("第一项已保存");
  await app.waitFor("第三项已保存");
  await app.waitFor("已取消");
  expect(app.shows("label:重试传输 second.txt")).toBe(false);
});

test("冲突可跳过、覆盖本批或重命名，批次决定不会影响下一批", async () => {
  const calls: string[] = [];
  const revealPaths: string[] = [];
  let batchCalls = 0;
  const names = ["first.txt", "second.txt", "third.txt"];
  const app = await open("./App.tsx", {
    platform: "windows",
    width: 332,
    height: 540,
    urlScheme: url,
    modules: { "rcp-native": {
      "Rex.connect": listing("/work", names.map(file)),
      "Rex.pickBatchDownloads": (chosen: string[]) => ({ directory: "C:\\Downloads", items: chosen.map(name => ({
        name, path: `C:\\Downloads\\${name}`, detail: "",
      })) }),
      "Rex.pick": { directory: "C:\\Downloads", paths: ["C:\\Downloads\\first.txt"], existing: "" },
      "Rex.copyBatch": () => { batchCalls++; return null; },
      "Rex.copyProgress": { detail: "8 B / 8 B, 1 / 1 项", bytes: 8, total: 8 },
      "Rex.revealDownload": (path: string) => {
        revealPaths.push(path);
        throw new Error("下载项已移动或删除");
      },
      "Rex.copy": (...args: unknown[]) => {
        const [, , , , , name, , , policy] = args;
        calls.push(`${name}:${policy}`);
        if (policy === "ask") return { state: "conflict", overwrite: true, detail: "目标已存在同名项" };
        if (policy === "skip") return { state: "skipped", detail: "按默认策略跳过" };
        if (policy === "rename") {
          return { state: "completed", detail: "已另存为 first (2).txt", destination: "C:\\Downloads\\first (2).txt" };
        }
        return { state: "completed", detail: "完成" };
      },
    } },
  });
  await app.press("label:first.txt");
  await app.keyboard.press("ctrl+a");
  await app.press("下载");
  await app.waitFor(batchConflictScope);
  expect(app.accessibility(batchConflictScope)?.checked).toBe("false");
  await app.press("跳过");
  await app.waitFor("label:同名冲突 >> text:/^second\\.txt$/");
  await app.press(batchConflictScope);
  await app.press("覆盖");
  await app.waitUntil(() => calls.length === 4);
  await app.waitFor("label:同名冲突", { state: "gone" });
  expect(calls).toEqual(["first.txt:ask", "second.txt:ask", "second.txt:overwrite", "third.txt:overwrite"]);
  expect(batchCalls).toBe(1);

  await app.press("label:first.txt");
  await app.press("下载");
  await app.waitFor("label:同名冲突");
  await app.press("重命名保留");
  await app.waitFor("已另存为 first (2).txt");
  expect(calls.slice(-2)).toEqual(["first.txt:ask", "first.txt:rename"]);
  await app.press("label:定位下载项 first.txt");
  await app.waitFor("下载项已移动或删除");
  expect(revealPaths).toEqual(["C:\\Downloads\\first (2).txt"]);

  await app.press("label:打开设置");
  await app.press("label:同名传输处理");
  await app.press("跳过同名项");
  await app.waitUntil(() => app.storage().transferConflictPolicy === "skip");
  await app.press("label:关闭设置");
  await app.press("下载");
  await app.waitFor("按默认策略跳过");
  expect(calls.at(-1)).toBe("first.txt:skip");
});

test("重命名保留只应用当前批次，复选框勾选和取消勾选在重启后保留", async () => {
  const names = ["first.txt", "second.txt"];
  const items = names.map(name => ({ name, path: `/tmp/downloads/${name}`, detail: "" }));
  const conflict = { state: "conflict", overwrite: true, detail: "目标已存在同名项" };
  const batchPolicies: string[] = [];
  const copies: string[] = [];
  const options: OpenOptions = {
    platform: "macos",
    height: 540,
    urlScheme: url,
    modules: { "rcp-native": {
      "Rex.connect": listing("/work", names.map(file)),
      "Rex.pickBatchDownloads": { directory: "/tmp/downloads", items },
      "Rex.copyBatch": (...args: BatchCall) => {
        batchPolicies.push(args[5]);
        return [conflict];
      },
      "Rex.copy": (...args: Parameters<typeof Rex.copy>) => {
        const [, , , , , name, , , policy] = args;
        copies.push(`${name}:${policy}`);
        if (policy === "ask") return conflict;
        return { state: "completed", detail: `${name} 已重命名` };
      },
    } },
  };
  async function startBatch(app: App) {
    await app.press("label:first.txt");
    await app.keyboard.press("cmd+a");
    await app.press("下载");
    await app.waitFor(batchConflictScope);
  }

  const app = await open("./App.tsx", options);
  await startBatch(app);
  expect(app.accessibility(batchConflictScope)?.checked).toBe("false");
  await app.press(batchConflictScope);
  await app.waitUntil(() => app.storage().applyConflictToBatch === "true");
  await app.press("重命名保留");
  await app.waitFor("second.txt 已重命名");
  expect(copies).toEqual(["first.txt:rename", "second.txt:rename"]);

  await startBatch(app);
  expect(batchPolicies).toEqual(["ask", "ask"]);
  expect(app.accessibility(batchConflictScope)?.checked).toBe("true");

  const checked = await open("./App.tsx", { ...options, storage: app.storage() });
  await startBatch(checked);
  expect(checked.accessibility(batchConflictScope)?.checked).toBe("true");
  await checked.press(batchConflictScope);
  await checked.waitUntil(() => checked.storage().applyConflictToBatch === "false");

  const unchecked = await open("./App.tsx", { ...options, storage: checked.storage() });
  await startBatch(unchecked);
  expect(unchecked.accessibility(batchConflictScope)?.checked).toBe("false");
});

test("多选复制整组路径，Delete 和右键删除使用同一组选中项", async () => {
  const requests: string[][] = [];
  let entries = [file("a.txt"), file("b.txt"), file("c.txt"), file("d.txt")];
  const app = await open("./App.tsx", {
    platform: "windows",
    urlScheme: url,
    modules: { "rcp-native": {
      "Rex.connect": listing("/work", entries),
      "Rex.list": () => listing("/work", entries),
      "Rex.removeEntries": (_pane: unknown, directory: string, names: string[]) => {
        requests.push([directory, ...names]);
        entries = entries.filter(item => !names.includes(item.name));
        return [];
      },
    } },
  });
  await app.press("label:a.txt");
  await app.keyboard.down("shift");
  await app.press("label:c.txt");
  await app.keyboard.up("shift");
  await app.keyboard.down("ctrl");
  await app.press("label:b.txt");
  await app.keyboard.up("ctrl");
  await app.waitFor("4 项 · 已选 2 项");
  await app.rightClick("label:c.txt");
  await app.press("label:复制路径");
  expect(app.clipboard()).toBe("/work/a.txt\n/work/c.txt");

  await app.keyboard.press("delete");
  await app.waitFor("删除 2 项？");
  await app.press("取消");
  expect(requests).toEqual([]);
  await app.rightClick("label:a.txt");
  await app.press("label:删除选中项");
  await app.press("label:确认删除所选项");
  await app.waitFor("label:a.txt", { state: "gone" });
  expect(requests).toEqual([["/work", "a.txt", "c.txt"]]);
  await app.waitFor("label:d.txt");
});

test("macOS 用 Cmd+A 全选文件", async () => {
  const app = await open("./App.tsx", {
    platform: "macos",
    urlScheme: url,
    modules: { "rcp-native": {
      "Rex.connect": listing("/work", [file("a.txt"), file("b.txt")]),
    } },
  });
  await app.press("label:a.txt");
  await app.keyboard.press("cmd+a");
  await app.waitFor("2 项 · 已选 2 项");
});

test("拖入文件和目录后，失败重试仍指向原主机和目录", async () => {
  const attempts: unknown[][] = [];
  const app = await open("./App.tsx", {
    platform: "macos",
    urlScheme: url,
    modules: { "rcp-native": {
      "Rex.connect": (pane: { server: string }) => listing(pane.server === "other" ? "/elsewhere" : "/work"),
      "Rex.list": (_pane: unknown, dir: string) => listing(dir),
      "Rex.droppedUploads": (uris: string[]) => uris.map((uri, index) => ({
        name: index === 0 ? "doc.txt" : "notes",
        path: uri.slice("file://".length),
        folder: index > 0,
        detail: "",
      })),
      "Rex.copy": (...args: unknown[]) => {
        attempts.push(args);
        if (attempts.length === 1) throw new Error("连接已断开");
        return { state: "completed", detail: "8 B / 8 B" };
      },
    } },
  });
  await app.waitFor("sample.txt");
  await app.dropFiles("id:file-list", ["file:///tmp/doc.txt", "file:///tmp/notes"]);
  await app.waitFor("失败");
  await app.waitFor("已完成");
  await app.openWithUrl("rcp-ui://browse?server=other&session=alt&block=alt");
  await app.press("label:重试传输 doc.txt");
  await app.waitUntil(() => attempts.length === 3);
  await app.waitFor("失败", { state: "gone" });
  expect(attempts[1]?.slice(5, 7)).toEqual(["notes", true]);
  expect(attempts[2]?.[0]).not.toBe(attempts[0]?.[0]);
  expect(attempts[2]?.slice(1)).toEqual(attempts[0]?.slice(1));
  await app.press("label:传输详情 doc.txt");
  await app.waitFor("text:lab\n/work/doc.txt");
});
