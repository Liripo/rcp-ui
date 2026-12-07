import { expect, open, test } from "nsh/test";

test("首次打开时可以找到快捷键", async () => {
  const app = await open("./App.tsx", { platform: "macos" });
  await app.waitFor("启用 Rex 快捷键");
  await app.waitFor("在终端面板按 Ctrl + Shift + J");
});

test("拒绝来自其他动作的链接", async () => {
  const app = await open("./App.tsx", { platform: "windows" });
  await app.openWithUrl("rcp-ui://upload?file=test");
  await app.waitFor("无效的文件面板链接");
});

test("从 Rex 进入目录，选择文件并下载", async () => {
  const parent = {
    path: "/work",
    truncated: false,
    entries: [{ name: "notes", file: false, symlink: false }],
  };
  const child = {
    path: "/work/notes",
    truncated: false,
    entries: [{ name: "sample.txt", file: true, symlink: false }],
  };
  const app = await open("./App.tsx", {
    platform: "macos",
    width: 410,
    height: 620,
    urlScheme: "rcp-ui://browse?server=lab&session=test&block=test",
    modules: {
      "rcp-native": {
        "Rex.connect": parent,
        "Rex.list": child,
        "Rex.copy": null,
        "Rex.progress": "128 B / 128 B",
        "Rex.startDirectory": "/Downloads",
        "Rex.pick": {
          paths: ["/Downloads/local-name.txt"],
          directory: "/Downloads",
          existing: "",
        },
      },
    },
  });
  await app.waitFor("notes");
  await app.press("打开 notes");
  await app.waitFor("sample.txt");
  await app.press("sample.txt");
  await app.press("下载");
  await app.waitFor("已完成");
  await app.waitFor("128 B / 128 B");
});

test("Markdown、MP4、点文件与目录按类型显示", async () => {
  const entries = [
    { name: "guide.MD", file: true },
    { name: "demo.Mp4", file: true },
    { name: ".gitconfig", file: true },
    { name: ".test.json", file: true },
    { name: "assets.mp4", file: false },
    { name: "alias.mp4", file: true, symlink: true },
    { name: "unknown.xyz", file: true },
  ].map((item) => ({ symlink: false, ...item }));
  const app = await open("./App.tsx", {
    platform: "windows",
    width: 410,
    height: 620,
    urlScheme: "rcp-ui://browse?server=lab&session=test&block=test",
    modules: {
      "rcp-native": {
        "Rex.connect": { path: "C:\\work", truncated: false, entries },
      },
    },
  });
  for (const type of [
    "Markdown",
    "视频",
    "配置",
    "JSON",
    "目录",
    "视频链接",
    "文件",
  ])
    await app.waitFor(type);
});

test("选择器分别记住两次传输的目录，取消保留原记录", async () => {
  const listing = {
    path: "/remote",
    truncated: false,
    entries: [{ name: "guide.md", file: true, symlink: false }],
  };
  const initial: string[] = [];
  let calls = 0;
  const app = await open("./App.tsx", {
    platform: "macos",
    urlScheme: "rcp-ui://browse?session=test&block=test",
    storage: {
      uploadDirectory: "/old/upload",
      downloadDirectory: "/old/download",
    },
    modules: {
      "rcp-native": {
        "Rex.connect": listing,
        "Rex.list": listing,
        "Rex.startDirectory": "/Downloads",
        "Rex.progress": "",
        "Rex.pick": (
          upload: boolean,
          _folder: boolean,
          _name: string,
          remembered: string,
        ) => {
          initial.push(remembered);
          if (initial.length === 2) return null;
          const directory = upload ? "/new/upload" : "/new/download";
          return { directory, paths: [directory + "/guide.md"], existing: "" };
        },
        "Rex.copy": () => {
          calls++;
        },
      },
    },
  });
  await app.waitFor("guide.md");
  await app.press("上传");
  await app.waitFor("已完成");
  await app.waitFor("刷新目录");
  expect(app.storage().uploadDirectory).toBe("/new/upload");
  expect(app.storage().downloadDirectory).toBe("/old/download");
  await app.press("guide.md");
  await app.press("下载");
  await app.waitUntil(() => initial.length === 2);
  expect(app.storage().downloadDirectory).toBe("/old/download");
  expect(calls).toBe(1);
  await app.press("下载");
  await app.waitUntil(() => calls === 2);
  expect(app.storage().downloadDirectory).toBe("/new/download");
  expect(initial).toEqual(["/old/upload", "/old/download", "/old/download"]);
});
