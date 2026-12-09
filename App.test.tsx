import { expect, open as openApp, test, type OpenOptions } from "nsh/test";
import { directorySegments } from "./src/panel";

const open = (entry: string, options?: OpenOptions) => openApp(entry, {
  locale: "zh-CN", ...options,
  modules: { ...options?.modules, "rcp-native": {
    "Rex.currentShortcut": { key: "ctrl+shift+j", configured: false },
    "Rex.activateMainWindow": async () => true,
    ...options?.modules?.["rcp-native"],
  } },
});

test("language follows the system and falls back to Chinese", async () => {
  const english = await open("./App.tsx", { platform: "macos", locale: "en-GB" });
  await english.waitFor("Open files from Rex");
  const chinese = await open("./App.tsx", { platform: "macos", locale: "fr-FR" });
  await chinese.waitFor("从 Rex 打开文件");
  await chinese.setLocaleSettings({ languages: ["fr-FR", "en-GB"] });
  await chinese.waitFor("Open files from Rex");
});

test("language switches both windows, persists, and can return to the system", async () => {
  const app = await open("./App.tsx", { platform: "macos" });
  await app.press("label:打开设置");
  await app.press("label:English");
  await app.waitFor("Settings");
  await app.press("label:Close settings");
  await app.waitFor("Open files from Rex");
  expect(app.storage().interfaceLanguage).toBe("en");

  const reopened = await open("./App.tsx", { platform: "macos", storage: app.storage() });
  await reopened.waitFor("Open files from Rex");
  await reopened.press("label:Open settings");
  await reopened.press("label:简体中文");
  await reopened.waitFor("界面语言");
  expect(reopened.storage().interfaceLanguage).toBe("zh");
  await reopened.press("label:跟随系统");
  expect(reopened.storage().interfaceLanguage).toBe("auto");
  await reopened.press("label:关闭设置");
  await reopened.waitFor("从 Rex 打开文件");
});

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

for (const [version, development] of [["安装版", false], ["开发版", true]] as const) {
  test(`${version}只在设置发现快捷键缺失时显示启用按钮`, async () => {
    let configured = false;
    let enabled = 0;
    const modules = { "rcp-native": {
      "Rex.isDevelopment": development,
      "Rex.developmentLink": null,
      "Rex.currentShortcut": () => ({ key: "ctrl+shift+j", configured }),
      "Rex.enableShortcut": () => { enabled++; configured = true; },
    } };
    const hint = "在远端终端面板按 Ctrl + Shift + J";
    const enable = "启用 Rex 快捷键";
    const app = await open("./App.tsx", { platform: "macos", modules });
    await app.waitFor("在设置中启用 Rex 快捷键");
    expect(app.shows(`text:${enable}`)).toBe(false);
    expect(enabled).toBe(0);

    await app.press("label:打开设置");
    await app.press(enable);
    await app.waitFor(`text:${enable}`, { state: "gone" });
    expect(enabled).toBe(1);

    const reopened = await open("./App.tsx", { platform: "macos", modules });
    await reopened.waitFor(hint);
    expect(reopened.shows(`text:${enable}`)).toBe(false);
    await reopened.press("label:打开设置");
    expect(reopened.shows(`text:${enable}`)).toBe(false);
    expect(enabled).toBe(1);

    configured = false;
    await reopened.press("label:关闭设置");
    await reopened.press("label:打开设置");
    await reopened.press(enable);
    await reopened.waitFor(`text:${enable}`, { state: "gone" });
    expect(enabled).toBe(2);
  });
}

test("重开窗口时读取已启用的 Rex 快捷键", async () => {
  const options: OpenOptions = {
    platform: "windows",
    modules: {
      "rcp-native": {
        "Rex.currentShortcut": { key: "ctrl+alt+k", configured: true },
        "Rex.enableShortcut": () => { throw new Error("已启用时无需重新写入配置"); },
      },
    },
  };
  const app = await open("./App.tsx", options);
  const hint = "在远端终端面板按 Ctrl + Alt + K";
  const enable = "role:button[启用 Rex 快捷键]";
  await app.waitFor(hint);
  await app.press("label:打开设置");
  expect(app.shows(enable)).toBe(false);

  const reopened = await open("./App.tsx", { ...options, storage: app.storage() });
  await reopened.waitFor(hint);
  await reopened.press("label:打开设置");
  expect(reopened.shows(enable)).toBe(false);
});

test("已保存的 Rex 快捷键仍可启用到当前窗口，失败后可重试", async () => {
  let configured = false;
  let attempts = 0;
  const app = await open("./App.tsx", {
    platform: "windows",
    modules: {
      "rcp-native": {
        "Rex.currentShortcut": () => ({ key: "ctrl+alt+k", configured }),
        "Rex.enableShortcut": () => {
          if (++attempts === 1) throw new Error("Rex 配置重载失败");
          configured = true;
        },
      },
    },
  });
  const enable = "role:button[启用 Rex 快捷键]";
  await app.waitFor("在设置中启用 Rex 快捷键");
  await app.press("label:打开设置");
  await app.press(enable);
  await app.waitFor("Rex 配置重载失败");
  expect(app.enabled(enable)).toBe(true);
  await app.press(enable);
  await app.waitFor(enable, { state: "gone" });
  await app.press("label:关闭设置");
  await app.waitFor("在远端终端面板按 Ctrl + Alt + K");
  expect(attempts).toBe(2);
});

test("macOS 默认收起到托盘，关闭时隐藏 Dock 图标，唤起时恢复", async () => {
  let dockVisible = true;
  const app = await open("./App.tsx", {
    platform: "macos",
    modules: { "rcp-native": { "Rex.setDockIconVisible": (visible: boolean) => { dockVisible = visible; } } },
  });
  const main = app.window("main");
  await app.press("label:打开设置");
  expect(app.accessibility("label:收起到系统托盘")?.checked).toBe("true");

  await main.pressClose();
  expect(main.state()?.visible).toBe(false);
  expect(app.window("settings").state()).toBeNull();
  expect(dockVisible).toBe(false);
  expect(app.quit()).toBe(false);

  await app.reopen();
  await app.waitUntil(() => main.state()?.visible === true);
  expect(dockVisible).toBe(true);
  await app.waitFor("未连接");

  await main.pressClose();
  await app.openWithUrl("rcp-ui://unsupported");
  await app.waitFor("无效的文件面板链接");
  expect(main.state()?.visible).toBe(true);
  expect(dockVisible).toBe(true);
});

test("退出应用选项立即保存并在重新启动后生效", async () => {
  const app = await open("./App.tsx", { platform: "windows" });
  await app.press("label:打开设置");
  await app.press("label:退出应用");
  await app.waitUntil(() => app.storage().closeBehavior === "quit");
  await app.waitUntil(() => app.accessibility("label:退出应用")?.checked === "true");

  const reopened = await open("./App.tsx", { platform: "windows", storage: app.storage() });
  await reopened.window("main").pressClose();
  expect(reopened.quit()).toBe(true);
});

test("从 macOS 应用菜单退出时关闭主窗口和设置窗口", async () => {
  const app = await open("./App.tsx", { platform: "macos" });
  await app.press("label:打开设置");
  expect(app.window("settings").state()?.visible).toBe(true);

  await app.quitRequest();
  expect(app.quit()).toBe(true);
  expect(app.window("main").state()).toBeNull();
  expect(app.window("settings").state()).toBeNull();
});

test("上下拖动分隔线可调整两个面板，重新打开时保留传输区高度", async () => {
  const viewport = { platform: "windows", width: 410, height: 620 } as const;
  const app = await open("./App.tsx", viewport);
  const divider = "label:调整目录列表和文件传输高度";
  const files = "id:directory-panel";
  const transfers = "id:transfer-panel";
  const height = (selector: string) => app.layout(selector)?.height ?? 0;
  await app.waitFor(divider);
  expect(height(transfers)).toBe(208);
  const fileHeight = height(files);

  await app.drag(divider, { y: -64 });
  expect(height(transfers)).toBe(272);
  expect(height(files)).toBe(fileHeight - 64);

  await app.keyboard.press("alt+shift+down");
  expect(height(transfers)).toBe(248);
  expect(height(files)).toBe(fileHeight - 40);

  const reopened = await open("./App.tsx", { ...viewport, storage: app.storage() });
  await reopened.waitUntil(() => reopened.layout(transfers)?.height === 248);
  await reopened.setViewport(332, 440);
  expect(reopened.layout(files)?.height ?? 0).toBeGreaterThanOrEqual(140);
  expect(reopened.layout(transfers)?.height ?? 0).toBeGreaterThanOrEqual(104);
  await reopened.setViewport(410, 620);
  expect(reopened.layout(transfers)?.height).toBe(248);
});

test("从标题栏右侧打开设置，更改 Rex 快捷键和恢复默认", async () => {
  let saved = "ctrl+alt+k";
  const app = await open("./App.tsx", {
    platform: "linux",
    width: 332,
    modules: {
      "rcp-native": {
        "Rex.currentShortcut": () => ({ key: saved, configured: true }),
        "Rex.setShortcut": (key: string) => {
          if (key === "ctrl+f8") throw new Error("无法保存此快捷键");
          saved = key;
          return key;
        },
      },
    },
  });
  await app.waitFor("在远端终端面板按 Ctrl + Alt + K");
  const settings = "label:打开设置";
  const logo = app.layout("label:查看项目信息");
  const gear = app.layout(settings);
  const connection = app.layout("未连接");
  expect(logo && gear && connection
    && logo.x + logo.width <= connection.x
    && connection.x + connection.width <= gear.x
    && gear.y <= connection.y && connection.y < gear.y + gear.height).toBe(true);
  expect(app.shows("text:RCP UI")).toBe(false);
  await app.press("label:查看项目信息");
  await app.waitFor("text:GitHub");
  await app.keyboard.press("escape");
  await app.waitFor("text:GitHub", { state: "gone" });
  expect(app.texts().includes("文件浏览器")).toBe(false);
  await app.hover(settings);
  await app.waitUntil(() => app.texts().includes("打开设置"));
  await app.press(settings);
  await app.waitFor("设置");
  const settingsWindow = app.window("settings");
  const initialSize = { width: 400, height: 520 };
  expect(settingsWindow.state()?.contentBounds.size).toEqual(initialSize);
  expect(app.shows("保存")).toBe(false);
  expect(app.shows("取消")).toBe(false);
  await app.waitFor("Rex 快捷键");
  const record = "label:录制快捷键";
  await app.press(record);
  await app.keyboard.press("k");
  await app.waitFor("按下组合键…");
  await app.keyboard.press("escape");
  await app.waitFor("按下组合键…", { state: "gone" });
  await app.waitFor("设置");
  await app.press(record);
  await app.keyboard.press("ctrl+f8");
  await app.waitFor("无法保存此快捷键");
  expect(settingsWindow.state()?.contentBounds.size).toEqual(initialSize);
  expect(saved).toBe("ctrl+alt+k");
  await app.press(record);
  await app.keyboard.press("alt+shift+k");
  await app.waitUntil(() => saved === "alt+shift+k");
  await app.press("label:关闭设置");
  await app.waitFor("在远端终端面板按 Alt + Shift + K");
  expect(settingsWindow.state()).toBeNull();

  await app.press(settings);
  await app.press("恢复默认快捷键");
  await app.waitUntil(() => saved === "ctrl+shift+j");
  await app.keyboard.press("escape");
  await app.waitFor("设置", { state: "gone" });
  await app.waitFor("在远端终端面板按 Ctrl + Shift + J");
});

test("选择字体后立即应用，下次启动读取所选字体", async () => {
  const modules = {
    "rcp-native": {
      "Rex.currentShortcut": { key: "ctrl+shift+j", configured: true },
      "Rex.installedFonts": ["Menlo", "Monaco"],
      "Rex.setShortcut": () => { throw new Error("修改字体无需重载 Rex"); },
    },
  };
  const app = await open("./App.tsx", { platform: "macos", modules });
  await app.waitFor("未连接");
  expect(app.spanStyle("未连接").fontFamily?.includes("PingFang SC")).toBe(true);
  await app.press("label:打开设置");
  await app.press("label:界面字体");
  await app.type("label:搜索字体", "Monaco");
  await app.press("Monaco");
  await app.waitUntil(() => app.storage().interfaceFont === "family:Monaco");
  await app.press("label:关闭设置");
  await app.waitUntil(() => app.spanStyle("未连接").fontFamily?.includes("Monaco") === true);

  const reopened = await open("./App.tsx", { platform: "macos", storage: app.storage(), modules });
  await reopened.waitFor("未连接");
  await reopened.waitUntil(() => reopened.spanStyle("未连接").fontFamily?.includes("Monaco") === true);
});

test("macOS 点选外观立即切换，关闭设置后保留所选外观", async () => {
  let rexAppearance = "dark";
  const modules = { "rcp-native": { "Rex.interfaceAppearance": () => rexAppearance } };
  const app = await open("./App.tsx", { platform: "macos", colorScheme: "light", modules });
  const emptyTitle = "从 Rex 打开文件";
  await app.waitFor(emptyTitle);
  await app.waitUntil(() => app.spanStyle(emptyTitle).color === "#d4d4d4ff");

  await app.press("label:打开设置");
  expect(app.accessibility("label:自动")?.checked).toBe("true");
  await app.press("label:浅色");
  await app.waitUntil(() => app.spanStyle("界面语言").color === "#525252ff");
  expect(app.window("settings").state()?.visible).toBe(true);
  await app.press("label:关闭设置");
  await app.waitUntil(() => app.spanStyle(emptyTitle).color === "#525252ff");
  expect(app.storage().interfaceAppearance).toBe("light");

  const reopened = await open("./App.tsx", { platform: "macos", colorScheme: "dark", storage: app.storage(), modules });
  await reopened.waitFor(emptyTitle);
  await reopened.waitUntil(() => reopened.spanStyle(emptyTitle).color === "#525252ff");
  await reopened.press("label:打开设置");
  await reopened.press("label:自动");
  await reopened.waitUntil(() => reopened.spanStyle("界面语言").color === "#d4d4d4ff");
  await reopened.press("label:关闭设置");
  await reopened.waitUntil(() => reopened.spanStyle(emptyTitle).color === "#d4d4d4ff");

  rexAppearance = "auto";
  await reopened.setColorScheme("light");
  await reopened.openWithUrl("rcp-ui://browse-appearance-test");
  await reopened.waitUntil(() => reopened.spanStyle(emptyTitle).color === "#525252ff");
  await reopened.setColorScheme("dark");
  await reopened.waitUntil(() => reopened.spanStyle(emptyTitle).color === "#d4d4d4ff");
});

test("读取不到 Rex 外观时跟随系统，Windows 可手动保存深色", async () => {
  const mac = await open("./App.tsx", { platform: "macos", colorScheme: "dark", modules: {
    "rcp-native": { "Rex.interfaceAppearance": null },
  } });
  const emptyTitle = "从 Rex 打开文件";
  await mac.waitFor(emptyTitle);
  await mac.waitUntil(() => mac.spanStyle(emptyTitle).color === "#d4d4d4ff");
  await mac.setColorScheme("light");
  await mac.waitUntil(() => mac.spanStyle(emptyTitle).color === "#525252ff");

  const windows = await open("./App.tsx", { platform: "windows", colorScheme: "dark" });
  await windows.waitFor(emptyTitle);
  await windows.waitUntil(() => windows.spanStyle(emptyTitle).color === "#d4d4d4ff");
  await windows.setColorScheme("light");
  await windows.waitUntil(() => windows.spanStyle(emptyTitle).color === "#525252ff");
  await windows.press("label:打开设置");
  await windows.press("label:深色");
  await windows.waitUntil(() => windows.spanStyle("界面语言").color === "#d4d4d4ff");
  await windows.press("label:关闭设置");
  await windows.waitUntil(() => windows.spanStyle(emptyTitle).color === "#d4d4d4ff");
  expect(windows.storage().interfaceAppearance).toBe("dark");
});

test("拒绝来自其他动作的链接", async () => {
  const app = await open("./App.tsx", { platform: "windows" });
  await app.openWithUrl("rcp-ui://upload?file=test");
  await app.waitFor("无效的文件面板链接");
});

test("同一 Rex 面板再次唤起时保留列表并刷新终端目录", async () => {
  const link = "rcp-ui://browse?session=test&block=one";
  const snapshot = (path: string, name: string) => ({
    path, truncated: false, entries: [{ name, file: true, symlink: false }],
  });
  let finishRefresh = (_directory: ReturnType<typeof snapshot>) => {};
  const refresh = new Promise<ReturnType<typeof snapshot>>((resolve) => { finishRefresh = resolve; });
  let connections = 0;
  const app = await open("./App.tsx", {
    platform: "macos",
    urlScheme: link,
    modules: {
      "rcp-native": {
        "Rex.connect": () => {
          connections++;
          return connections === 1 ? snapshot("/first", "old.txt") : snapshot("/other", "other.txt");
        },
        "Rex.list": (_pane: unknown, path: string) => {
          expect(path).toBe("");
          return refresh;
        },
      },
    },
  });
  await app.waitFor("old.txt");
  const reopening = app.openWithUrl(link);
  await app.waitUntil(() => app.texts().some((text) => text.includes("正在刷新…")));
  expect(app.enabled("label:old.txt")).toBe(false);
  expect(connections).toBe(1);

  finishRefresh(snapshot("/new", "new.txt"));
  await reopening;
  await app.waitFor("new.txt");
  await app.waitFor("old.txt", { state: "gone" });
  expect(app.enabled("label:new.txt")).toBe(true);

  await app.openWithUrl("rcp-ui://browse?session=test&block=two");
  await app.waitFor("other.txt");
  await app.waitFor("new.txt", { state: "gone" });
  expect(connections).toBe(2);
});

test("刷新在原位更新目录并保留仍存在的选中项", async () => {
  const original = { name: "keep.txt", file: true, symlink: false };
  const snapshot = { path: "/work", truncated: false, entries: [original] };
  let finishRefresh = (_directory: typeof snapshot) => {};
  const result = new Promise<typeof snapshot>(resolve => { finishRefresh = resolve; });
  const app = await open("./App.tsx", {
    platform: "windows",
    urlScheme: "rcp-ui://browse?session=test&block=test",
    modules: { "rcp-native": {
      "Rex.connect": snapshot,
      "Rex.list": (_pane: unknown, path: string) => {
        expect(path).toBe("/work");
        return result;
      },
    } },
  });
  await app.press("keep.txt");
  const refreshing = app.press("label:刷新目录");
  try {
    await app.waitUntil(() => app.texts().includes("1 项 · 已选 1 项 · 正在刷新…"));
    expect(app.shows("keep.txt")).toBe(true);
  } finally {
    finishRefresh({ ...snapshot, entries: [original, { ...original, name: "new.txt" }] });
    await refreshing;
  }
  await app.waitFor("new.txt");
  await app.waitFor("2 项 · 已选 1 项");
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
        "Rex.copyProgress": { detail: "2097152 B / 2097152 B, 1 / 1 项", bytes: 2097152, total: 2097152 },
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
  await app.waitFor("2.0 MB / 2.0 MB");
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

test("连接状态和按钮使用常规字重", async () => {
  const app = await open("./App.tsx", {
    platform: "windows",
    modules: { "rcp-native": { "Rex.currentShortcut": { key: "ctrl+shift+j", configured: false } } },
  });
  await app.waitFor("未连接");
  expect(app.spanStyle("未连接").fontWeight).toBe(400);
  await app.press("label:打开设置");
  const enableButton = "text:/^启用 Rex 快捷键$/";
  await app.waitFor(enableButton);
  expect(app.spanStyle(enableButton).fontWeight).toBe(400);
});

test("设置标题栏在浅色和深色中保持高对比度", async () => {
  const app = await open("./App.tsx", { platform: "windows" });
  await app.press("label:打开设置");
  function luminance(color: string) {
    const channels = [1, 3, 5].map(offset => parseInt(color.slice(offset, offset + 2), 16) / 255)
      .map(value => value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4);
    return (channels[0] ?? 0) * 0.2126 + (channels[1] ?? 0) * 0.7152 + (channels[2] ?? 0) * 0.0722;
  }
  for (const mode of ["浅色", "深色"]) {
    await app.press(`label:${mode}`);
    const foreground = app.spanStyle("id:settings-title-bar >> text:设置").color;
    const background = app.viewStyle("id:settings-title-bar")?.backgroundColor;
    if (!background) throw new Error("设置标题栏必须有不透明底色");
    const first = luminance(foreground), second = luminance(background);
    expect((Math.max(first, second) + 0.05) / (Math.min(first, second) + 0.05)).toBeGreaterThanOrEqual(7);
    expect(app.spanStyle("id:settings-title-bar >> text:设置").fontWeight).toBe(400);
  }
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
  const name = "quarterly-goals-planning-workshop-retrospective-for-the-desktop-team.pptx";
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
