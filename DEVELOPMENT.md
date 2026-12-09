# 开发 RCP UI

在 Windows 或 macOS 上运行、测试和打包源码。应用的安装与使用步骤见 [README](./README.md)。

## 准备环境

安装以下工具：

| 工具 | 用途 |
| --- | --- |
| [NSH 0.8.0](https://github.com/longbridge/nsh/releases/tag/v0.8.0) | 运行、检查、测试和打包应用 |
| Rust 1.99 或更新版本 | 编译 Rust 扩展 |
| Xcode Command Line Tools | 在 macOS 上编译和打包 |
| Visual Studio 的 C++ 桌面工具链 | 在 Windows 上编译 |
| Inno Setup 6 | 生成 Windows EXE 安装程序 |
| Node.js 24 | 测试和运行发布脚本 |

本机还需安装 Rex，并能运行 Rex CLI。Rex 桌面客户端和服务器需要支持 `terminal.list_dir`。使用 `rex cp` 的连接还需要服务器支持创建 fs block。

以下命令均在包含 [nsh.json](./nsh.json) 的仓库根目录执行。

## 运行源码

### Windows

在 PowerShell 中运行：

```powershell
nsh run --target windows
```

Windows 的默认目标是 `windows`，也可以直接运行 `nsh run`。

### macOS

在终端中运行：

```sh
nsh run --target macos
```


### 在开发窗口使用 Rex 快捷键

1. 运行 `nsh run`。
2. 首次使用时，打开开发窗口的设置，点 **启用 Rex 快捷键**。
3. 在 Rex 中聚焦远端终端面板，按 **Ctrl + Shift + J**。文件面板显示该主机的当前目录。

快捷键记住当前项目目录。开发宿主重启或换端口后，会在同一项目下登记新的收件目录，Rex 会把链接发到最新启动的开发窗口。安装版通过系统 `rcp-ui://` 链接接收请求。

将开发窗口收起到托盘后，可以继续用快捷键唤起它。结束 `nsh run` 后，需要先启动开发宿主。

从按端口绑定的旧版升级时，在开发窗口的设置中启用一次即可保留按键并迁移绑定。改用安装版时，可在安装版设置中启用快捷键。手动修改过的 `rcp_ui.lua` 会保留。

## 检查和测试

依次运行类型检查、构建和测试：

```sh
nsh check
nsh build
nsh test
```

本机安装了 Rex 时，可用其 Lua 引擎检查快捷键的本地、远端以及开发、安装模式。测试会拦截打开程序和文件写入：

```sh
rex --autostart=false config check --json tests/shortcut.lua
```


## 打包安装程序

### Windows EXE

确认已安装 Inno Setup 6，在 PowerShell 中执行：

```powershell
.\release\windows.ps1
```

脚本从 `nsh.json` 读取版本，在 `dist/` 生成 Windows x64 EXE 安装程序。

安装程序为当前用户注册 `rcp-ui://` 协议，卸载时清理注册。Windows 构建工作流会实际安装和卸载安装包，验证包含空格和中文的安装路径、链接参数和协议清理。

### macOS DMG

选择架构后执行对应命令。

Apple Silicon：

```sh
./release/macos.sh arm64
```

Intel：

```sh
./release/macos.sh x86_64
```

省略架构参数时，脚本使用本机架构。输出的 DMG 位于 `dist/`，包含应用和 **Applications** 快捷方式。脚本会精简可执行文件的符号、补入第三方许可，再对应用做临时签名并验证磁盘映像。

正式分发时，在钥匙串中安装带私钥的 **Developer ID Application** 证书，并用 `xcrun notarytool store-credentials` 保存公证凭证。运行打包脚本时提供签名身份和已保存的凭证名称。

```sh
RCP_UI_MACOS_SIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)" \
RCP_UI_MACOS_NOTARY_PROFILE="rcp-ui" \
./release/macos.sh arm64
```

设置签名身份后，脚本会为应用启用 Hardened Runtime，并对应用和 DMG 进行正式签名。设置公证凭证名称后，脚本还会提交 DMG，在 Apple 公证通过并附上票据后将产物移入 `dist/`。

## 发布版本

1. 更新 `nsh.json` 的 `version`，提交并推送变更。
2. 为该提交创建与应用版本一致的 `vX.Y.Z` 标签并推送。

在 PowerShell 中，可从应用配置读取版本并创建标签：

```powershell
$version = (Get-Content nsh.json -Raw | ConvertFrom-Json).version
git tag "v$version"
git push origin "refs/tags/v$version"
```

推送版本标签会自动启动 **Desktop release**。发布流程固定标签对应的提交，再调用桌面构建工作流进行检查、测试和打包。Windows x64、macOS Apple Silicon 和 macOS Intel 的构建均成功后，流程校验安装包版本和完整性，生成 `SHA256SUMS.txt`。安装包上传完成后才公开 Release。上传失败时保留草稿，已公开的版本不可覆盖。参见 [发布工作流](./.github/workflows/release.yml)。

已有标签需要重新构建时，手动运行 **Desktop release**，在 `tag` 输入框填写完整标签。`vX.Y.Z-rc.1` 等预发布标签会标为预发布。

## 修改传输功能

按修改范围选择源码入口：

| 修改范围 | 入口 |
| --- | --- |
| 界面与队列 | [App.tsx](./App.tsx)、[src/panel.ts](./src/panel.ts) |
| Rex 桥接和终端目录 | [lib.rs](./ext/rcp-native/src/lib.rs) |
| SFTP 会话与连接进程 | [connection.rs](./ext/rcp-native/src/connection.rs) |
| SFTP 目录浏览、文件及文件夹传输 | [sftp.rs](./ext/rcp-native/src/sftp.rs) |
| 下载暂存、覆盖保护与 Rex 传输 | [transfer.rs](./ext/rcp-native/src/transfer.rs) |
| 暂停、继续与任务标识 | [transfer_control.rs](./ext/rcp-native/src/transfer_control.rs) |
| 系统选择器与目录记忆 | [picker.rs](./ext/rcp-native/src/picker.rs)、[src/panel.ts](./src/panel.ts) |
| Rex 快捷键集成 | [shortcut.rs](./ext/rcp-native/src/shortcut.rs)、[rcp_ui.lua](./integration/rcp_ui.lua) |

修改 SFTP 会话时，参考 [NyaTerm 的会话管理](https://github.com/nyakang/nyaterm/blob/main/crates/nyaterm-files/src/sftp/session.rs)。本项目使用发布版 `russh-sftp`，由系统 OpenSSH 处理 SSH 配置、密钥、代理和跳板机。

修改传输逻辑时，保留以下行为：

- 单一 `ssh://` 地址的主机使用 SFTP。本机、非 SSH 主机和配置多个地址的主机使用 `rex cp`。
- 按主机复用 SFTP 会话，连接失效后在下次操作时重建。正常退出应用时关闭连接。
- 下载先写入目标位置所在卷的临时目录。完成后移入所选位置，覆盖前重新检查目标文件的大小和修改时间。
- SFTP 上传先写入远端临时目录，完成后用不覆盖目标的重命名操作发布。
- 暂停状态由原生任务控制器持有，通过 Tokio watch 在分块边界等待；恢复沿用打开的文件和偏移。界面在收到确认后显示已暂停。任务标识只控制匹配的活动任务，结束后不能影响后续任务。
- 使用 `rex cp` 上传时，检查后出现的同名项按 Rex 的覆盖语义处理。

修改界面时，遵循 [界面设计约定](./DESIGN.md)。

列表顶部的 `..` 入口参考 [NyaTerm 的上级目录行](https://github.com/nyakang/nyaterm/blob/ac33aac20cb5d780aa216b2a398e373b211a1b39/crates/nyaterm-file-browser-gpui/src/transfer_view/entry.rs#L26)，双击或按 Enter 进入，不计入文件数。

验证 SFTP 暂停和继续时，将 `RCP_TEST_SERVER` 设为 Rex 主机标签，并填写对应的 `RCP_TEST_SESSION` 和 `RCP_TEST_BLOCK`。然后运行以下命令。

```sh
cargo test --manifest-path ext/rcp-native/Cargo.toml remote_sftp_pause_resume_preserves_data_and_staging -- --ignored
```

该测试在远端 `/tmp` 独立目录内验证上传和下载暂停、目标发布与内容完整性，结束后清理测试文件。
