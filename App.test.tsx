import { expect, open, test } from "nsh/test";
import { directorySegments } from "./src/panel";

test("路径层级保留 POSIX、Windows 和共享目录根路径", () => {
  expect(directorySegments("/")).toEqual([{name: "/", path: "/"}]);
  expect(directorySegments("C:\\work\\notes")).toEqual([
    {name: "C:\\", path: "C:\\"},
    {name: "work", path: "C:\\work"},
    {name: "notes", path: "C:\\work\\notes"},
  ]);
  expect(directorySegments("\\\\cpu\\share\\work")).toEqual([
    {name: "\\\\cpu\\share\\", path: "\\\\cpu\\share\\"},
    {name: "work", path: "\\\\cpu\\share\\work"},
  ]);
  expect(directorySegments("")).toEqual([]);
});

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
  await app.press("notes");
  await app.keyboard.press("Enter");
  await app.waitFor("sample.txt");
  await app.press("sample.txt");
  await app.press("下载");
  await app.waitFor("已完成");
  await app.waitFor("128 B / 128 B");
});

test("文件行右侧显示大小，目录与未知大小显示横线", async () => {
  const entries = [
    { name: "guide.MD", file: true, size: 1115 },
    { name: "demo.Mp4", file: true, size: 52 * 1024 * 1024 },
    { name: ".gitconfig", file: true },
    { name: ".test.json", file: true, size: 0 },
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
  for (const size of ["1.1 KB", "52.0 MB", "0 B", "—"])
    await app.waitFor(size);
});

test("标题和按钮使用常规字重", async () => {
  const app = await open("./App.tsx", { platform: "windows" });
  await app.waitFor("文件浏览器");
  expect(app.spanStyle("文件浏览器").fontWeight).toBe(400);
  expect(app.spanStyle("启用 Rex 快捷键").fontWeight).toBe(400);
});

test("上级目录行支持键盘进入，根目录不显示入口", async () => {
  const app = await open("./App.tsx", {
    platform: "windows",
    urlScheme: "rcp-ui://browse?session=test&block=test",
    modules: {
      "rcp-native": {
        "Rex.connect": {path: "/work/notes", truncated: false, entries: []},
        "Rex.list": {path: "/", truncated: false, entries: []},
      },
    },
  });
  await app.waitFor("..");
  await app.press("上一级目录");
  await app.keyboard.press("enter");
  await app.waitFor("/");
  expect(app.layout("上一级目录")).toBe(null);
});

test("文件名悬停显示完整名称", async () => {
  const name = "BixBench_bix-16-q1_研究复盘_总稿风格.pptx";
  const app = await open("./App.tsx", {
    platform: "windows", width: 332,
    urlScheme: "rcp-ui://browse?session=test&block=test",
    modules: {"rcp-native": {"Rex.connect": {
      path: "/work", truncated: false, entries: [{name, file: true, symlink: false, size: 4096}],
    }}},
  });
  await app.waitFor(name);
  await app.hover(name);
  await app.waitUntil(() => app.texts().filter(text => text === name).length >= 2);
  expect(app.viewStyle("id:hover-tooltip")?.backgroundColor).toBe("#ffffffff");
});

test("路径每个层级展开子目录并跳转", async () => {
  const visited: string[] = [];
  const app = await open("./App.tsx", {
    platform: "windows",
    urlScheme: "rcp-ui://browse?session=test&block=test",
    modules: {"rcp-native": {
      "Rex.connect": {path: "/home/user/work", truncated: false, entries: [
        {name: "notes", file: false, symlink: false},
      ]},
      "Rex.list": (_pane: unknown, path: string) => {
        visited.push(path);
        return {path, truncated: false, entries: path === "/home/user" ? [
          {name: "work", file: false, symlink: false},
          {name: "archive", file: false, symlink: false},
          {name: "private.txt", file: true, symlink: false},
        ] : []};
      },
    }},
  });
  await app.waitFor("notes");
  expect(visited).toEqual([]);
  await app.press("work");
  await app.waitFor("label:跳转到 /home/user/work/notes");
  expect(visited).toEqual([]);
  await app.keyboard.press("escape");
  await app.press("user");
  await app.waitFor("label:跳转到 /home/user/archive");
  await app.waitFor("archive");
  expect(visited).toEqual(["/home/user"]);
  expect(app.layout("private.txt")).toBe(null);
  await app.waitFor("notes");
  await app.press("label:跳转到 /home/user/archive");
  await app.waitFor("label:展开 /home/user/archive 的子目录");
  expect(visited).toEqual(["/home/user", "/home/user/archive"]);
  await app.press("home");
  await app.waitUntil(() => visited.at(-1) === "/home");
  await app.waitFor("没有子目录");
  await app.waitFor("label:展开 /home/user/archive 的子目录");
});

test("路径子目录读取失败可重试，空目录显示提示", async () => {
  let attempts = 0;
  const app = await open("./App.tsx", {
    platform: "windows",
    urlScheme: "rcp-ui://browse?session=test&block=test",
    modules: {"rcp-native": {
      "Rex.connect": {path: "/home/work", truncated: false, entries: []},
      "Rex.list": () => {
        if (++attempts === 1) throw new Error("没有访问权限");
        return {path: "/home", truncated: false, entries: []};
      },
    }},
  });
  await app.waitFor("label:展开 /home 的子目录");
  await app.press("label:展开 /home 的子目录");
  await app.waitFor("没有访问权限");
  await app.press("重试");
  await app.waitFor("没有子目录");
  expect(attempts).toBe(2);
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
  await app.press("上传文件");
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

test("右键下载使用右键所指文件", async () => {
  let picked = "";
  const app = await open("./App.tsx", {
    platform: "windows",
    urlScheme: "rcp-ui://browse?session=test&block=test",
    modules: {
      "rcp-native": {
        "Rex.connect": {
          path: "/work", truncated: false,
          entries: ["first.md", "second.md"].map(name => ({name, file: true, symlink: false})),
        },
        "Rex.pick": (_upload: boolean, _folder: boolean, name: string) => {
          picked = name;
          return null;
        },
      },
    },
  });
  await app.waitFor("first.md");
  await app.press("first.md");
  await app.rightClick("second.md");
  await app.press("id:download-entry");
  await app.waitUntil(() => picked !== "");
  expect(picked).toBe("second.md");
});

test("右键重命名保留失败输入并刷新新名称", async () => {
  let current = "old.md";
  let attempts = 0;
  const listing = () => ({path: "/work", truncated: false, entries: [{name: current, file: true, symlink: false}]});
  const app = await open("./App.tsx", {
    platform: "windows",
    urlScheme: "rcp-ui://browse?session=test&block=test",
    modules: {
      "rcp-native": {
        "Rex.connect": listing(),
        "Rex.list": listing,
        "Rex.rename": (_pane: unknown, directory: string, old: string, name: string) => {
          expect(directory).toBe("/work");
          expect(old).toBe("old.md");
          attempts++;
          if (attempts === 1) throw new Error("已存在同名文件或文件夹");
          current = name;
        },
      },
    },
  });
  await app.waitFor("old.md");
  await app.rightClick("old.md");
  await app.press("重命名");
  await app.keyboard.press("ctrl+a");
  await app.type("新名称", "new.md");
  await app.press("保存");
  await app.waitFor("已存在同名文件或文件夹");
  await app.type("新名称", "");
  await app.keyboard.press("ctrl+a");
  await app.type("新名称", "最终.md");
  await app.press("保存");
  await app.waitFor("最终.md");
  expect(attempts).toBe(2);
});
