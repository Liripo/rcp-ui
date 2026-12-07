# RCP UI

<img src="assets/rcp-ui.png" alt="RCP UI 应用图标" width="112" height="112">

在 Rex 的终端按 **Ctrl + Shift + J**，在桌面文件面板里浏览当前终端的目录，通过 `rex cp` 上传和下载文件或整个文件夹。面板只装在本机。远端沿用已配对的 Rex 服务。

## 安装

正式版发布后，从 [GitHub Releases](https://github.com/Liripo/rcp-ui/releases) 下载对应的安装程序。

| 平台 | 安装包 | 安装后 |
| --- | --- | --- |
| macOS · Apple Silicon | `rcp-ui-版本-macos-arm64.pkg` | 双击安装，在「应用程序」打开 RCP UI |
| Windows · x64 | `rcp-ui-版本-windows-x64-setup.exe` | 双击安装，从开始菜单打开 RCP UI |

首次打开后，点 **启用 Rex 快捷键**。这会在当前用户的 Rex 配置目录写入 `rcp_ui.lua`，往 `init.lua` 追加一行并执行 `rex config reload`。接下来在 Rex 中聚焦一个终端，按 **Ctrl + Shift + J**。普通 SSH 会话内再执行的 `ssh` 不会切换 Rex 的目标主机。浏览远端时应使用 Rex 自己的 **Remote Hosts** 连接。

需要支持 `rex cp` 和 `terminal.list_dir` 的 Rex 桌面客户端和服务器，并允许服务器创建 fs block。Windows 使用 Rex 安装程序附带的 `rex.exe`，或者系统 PATH 上的 Rex CLI。文件选择器使用系统原生的打开、另存为和文件夹对话框。开发预览的安装包使用 macOS 临时签名，Windows 安装程序和 macOS 安装器未使用发行证书。

## 文件操作

- 点文件或文件夹选中，点目录行末的箭头进入。工具栏右侧可以返回上一级或刷新。路径来自当前 Rex 面板。
- **上传**可多选本地文件，旁边的文件夹按钮递归上传一个文件夹。**下载**文件时弹出「另存为」，可直接改名；下载文件夹时选择保存它的父目录。两种方向首次均从系统下载目录打开，此后分别记住上一次确认的本地目录。目录失效会回到系统下载目录，取消不改写记录。窗口底部显示下载目录。
- 队列按顺序执行。`rex cp --progress` 提供字节与条目进度。失败会保留 Rex 返回的原因。重新用快捷键切换会话时，已排队的任务仍使用其原始会话和目录。
- 上传前检查远端同名项并跳过，检查与复制之间若有其他程序同时创建同名项，按 Rex 的覆盖语义处理。下载先写入同卷临时目录，完成后移入所选位置。另存为时可以确认覆盖普通文件，排队期间发现该文件的大小或修改时间改变则停止覆盖。文件夹下载始终保留已有同名项。
- 文件和传输列表按类型显示图标，例如 Markdown 标记、视频场记板、图片、压缩包和 JSON 花括号，目录右侧同时显示类型文字。服务器截短列表时，面板会标明「仅显示部分结果」。

需要自定义快捷键时修改 Rex 配置目录里的 `rcp_ui.lua`，然后执行 `rex config reload`。卸载集成时，先从 `init.lua` 删除带有 `-- Liripo/rcp-ui` 的加载行，再删除 `rcp_ui.lua` 并重载配置。

## 从源码运行

安装 [NSH 0.8.0](https://github.com/longbridge/nsh/releases/tag/v0.8.0) 和 Rust 1.99。Mac 需要 Xcode Command Line Tools；Windows 需要 Visual Studio 的 C++ 桌面工具链。Windows 制作安装程序时还需要 Inno Setup 6。

```sh
nsh check
nsh build
nsh test
nsh run --target macos
# Windows
nsh run --target windows
```

macOS 打包执行 `./release/macos.sh`。Windows 在 PowerShell 中执行 `.\release\windows.ps1`。两个脚本分别调用 `nsh package --target macos` 和 `nsh package --target windows`，安装包写入 `dist/`。若 Mac 的 Rust 编译器提示找不到 LLVM 动态库，在当前 shell 设置 `export DYLD_FALLBACK_LIBRARY_PATH="$(rustc --print sysroot)/lib"` 后重试。

可在本机 Rex 终端额外运行真实往返测试。设置 `RCP_TEST_SESSION` 和 `RCP_TEST_BLOCK` 为本机正在运行的会话与终端面板 ID，再执行以下命令。测试创建临时目录，覆盖文件、目录、Unicode、方括号及重名保护。

```sh
cargo test --manifest-path ext/rcp-native/Cargo.toml local_rex_roundtrip -- --ignored
```

## 发布

GitHub Actions 在推送到 main、提交 PR 或手动运行时构建并测试，在构建记录中保留安装包。准备发布时，将 `nsh.json` 的版本更新为目标版本，并推送与之相符的 `vX.Y.Z` 标签。两个平台都通过后，工作流才会创建 Release 并附上两个安装包及 SHA-256 校验清单。

界面使用 NSH 和 shadcn-nsh 的 neutral 主题。组件与图标许可见 [第三方声明](src/ui/vendor/NOTICE)。
