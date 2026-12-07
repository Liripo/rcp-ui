# 开发 RCP UI

在 Windows 或 macOS 上运行、测试和打包源码。应用的安装与使用步骤见 [README](../README.md)。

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

以下命令均在包含 [nsh.json](../nsh.json) 的仓库根目录执行。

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

如果编译器提示找不到 LLVM 动态库，设置库路径后重试：

```sh
export DYLD_FALLBACK_LIBRARY_PATH="$(rustc --print sysroot)/lib"
nsh run --target macos
```

首次运行需要编译 Rust 扩展。保持开发进程运行以接收源码热更新，按 **Ctrl + C** 停止进程。需要查看详细日志时，给 `nsh run` 追加 `-v`。

### 在开发窗口使用 Rex 快捷键

1. 运行 `nsh run`。
2. 在开发窗口点 **启用 Rex 快捷键**。
3. 回到 Rex，在目标终端面板按 **Ctrl + Shift + J**。文件面板显示该终端所在主机的当前目录。

每个开发服务端口使用独立的 `.nsh/shortcut-inbox/<端口>` 目录接收快捷键请求，原生宿主重编译后继续使用同一目录。NSH 开发宿主不注册系统 URL 协议，因此 Lua 将链接写入这个目录，应用每 150 毫秒接收一次。安装版通过系统 `rcp-ui://` 链接接收请求。

切换开发服务端口，或改用安装版时，在目标窗口重新启用快捷键。启用操作会更新 Rex 配置目录中的 `rcp_ui_launch.lua`。手动修改过的 `rcp_ui.lua` 会保留；旧版脚本若未读取 `rcp_ui_launch`，备份后删除它，再重新启用快捷键。

## 检查和测试

依次运行类型检查、构建和测试：

```sh
nsh check
nsh build
nsh test
```

运行发布脚本测试：

```sh
node --test tests/release/release.test.mjs
```

需要单独验证 Rust 扩展时，运行：

```sh
cargo test --manifest-path ext/rcp-native/Cargo.toml --locked
```

真实传输测试默认跳过。按下面的步骤选择目标后再运行。

### 验证快捷键集成

确认本机 Rex 服务正在运行，再执行：

```sh
cargo test --manifest-path ext/rcp-native/Cargo.toml shortcut:: -- --include-ignored
```

这组测试会实际启用本机 Rex 快捷键并重载配置，验证重复启用不会追加加载项。测试结束后，回到 `nsh run` 窗口重新启用快捷键，以恢复开发窗口的接收路径。测试还会用临时错误配置验证预检查失败时不改写文件。现有 Rex 配置有错误时，先按报错中的路径和原因修复配置，再重新启用。

### 验证本机 Rex 传输

1. 在待测试的本机 Rex 终端中执行 `rex whoami --json`，确认会话和终端面板 ID。
2. 在运行 Cargo 的 shell 中设置 `RCP_TEST_SESSION` 和 `RCP_TEST_BLOCK`。
3. 运行往返测试。

```sh
cargo test --manifest-path ext/rcp-native/Cargo.toml local_rex_roundtrip -- --ignored
```

测试创建临时目录，验证文件、文件夹、Unicode 文件名、方括号文件名和重名保护。

### 验证远端 SFTP 并测量下载耗时

选择已在 Rex 配对的 SSH 主机。远端需要提供 OpenSSH 兼容的 SFTP 子系统，并允许在 `/tmp` 创建测试目录。

1. 选择远端现有的非空普通文件作为下载样本。
2. 在本机 shell 中设置下表中的环境变量。
3. 运行远端往返和计时测试。

| 环境变量 | 取值 |
| --- | --- |
| `RCP_TEST_SERVER` | Rex 中已配对的 SSH 主机标签 |
| `RCP_TEST_SESSION` | 该主机上正在运行的会话 ID |
| `RCP_TEST_BLOCK` | 该会话内的终端面板 ID |
| `RCP_TEST_DIRECTORY` | 下载样本所在的远端绝对目录 |
| `RCP_TEST_FILE` | 下载样本的文件名 |
| `RCP_TEST_OUTPUT` | 尚未用于此测试的本机绝对目录，供保存下载文件和结果 |

使用 `rex hosts --json` 查看主机标签。在选定的远端 Rex 终端中运行 `rex whoami --json`，确认会话和终端面板 ID。

```sh
cargo test --release --manifest-path ext/rcp-native/Cargo.toml remote_sftp_roundtrip_and_timing -- --ignored --nocapture
```

测试在远端 `/tmp` 创建并清理自己的临时目录，验证文件和文件夹往返、符号链接、重名保护及断线重连。旧的 `rex cp` 与复用 SFTP 会话的下载各交替测量五次，逐次比较内容。首次连接并下载的耗时单独记录，结果写入输出目录的 `results.json`。计时包含下载暂存和保存，不包含系统选择器、界面调度及排队等待。

需要逐项诊断 SFTP 请求耗时时，保留相同环境变量和上次测试输出，再运行：

```sh
cargo test --release --manifest-path ext/rcp-native/Cargo.toml remote_sftp_request_profile -- --ignored --nocapture
```

诊断会重新连接，分别记录连接、读取属性、打开文件、读取内容和关闭文件的耗时。结果写入 `profile.json`。

### 验证远端重命名

设置上表中的 `RCP_TEST_SERVER`、`RCP_TEST_SESSION` 和 `RCP_TEST_BLOCK`，再运行：

```sh
cargo test --manifest-path ext/rcp-native/Cargo.toml remote_rename_preserves_conflicts_and_directory_contents -- --ignored
```

测试仅在远端 `/tmp` 创建的独立目录内操作，验证文件和非空文件夹重命名、同名保护，并清理测试目录。

## 打包安装程序

### Windows EXE

确认已安装 Inno Setup 6，在 PowerShell 中执行：

```powershell
.\release\windows.ps1
```

脚本从 `nsh.json` 读取版本，在 `dist/` 生成 Windows x64 EXE 安装程序。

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

省略架构参数时，脚本使用本机架构。输出的 DMG 位于 `dist/`，包含应用和 **Applications** 快捷方式。脚本会补入第三方许可、重新签名应用，并验证磁盘映像。

## 发布版本

1. 更新 `nsh.json` 的 `version`，提交变更。
2. 等待 main 分支上的 **Desktop checks and packages** 工作流通过。
3. 检出已通过检查的 main 提交。
4. 为该提交创建与应用版本一致的 `vX.Y.Z` 标签，并推送标签。

在 PowerShell 中，可从应用配置读取版本并创建标签：

```powershell
$version = (Get-Content nsh.json -Raw | ConvertFrom-Json).version
git tag "v$version"
git push origin "v$version"
```

已有标签需要重新构建时，手动运行 **Desktop release**，在 `tag` 输入框填写完整标签。`vX.Y.Z-rc.1` 等预发布标签会标为预发布。

日常检查使用 [desktop.yml](../.github/workflows/desktop.yml)。工作流在推送 main、提交 PR 或手动运行时检查、测试和打包，安装包保留 14 天。

标签发布使用 [release.yml](../.github/workflows/release.yml)。发布流程固定标签对应的提交，再调用桌面构建工作流。Windows x64、macOS Apple Silicon 和 macOS Intel 的构建均成功后，流程校验安装包版本和完整性，生成 `SHA256SUMS.txt`。安装包上传完成后才公开 Release。上传失败时保留草稿，已公开的版本不可覆盖。

## 修改传输功能

按修改范围选择源码入口：

| 修改范围 | 入口 |
| --- | --- |
| 界面与队列 | [App.tsx](../App.tsx)、[src/panel.ts](../src/panel.ts) |
| Rex 桥接和终端目录 | [lib.rs](../ext/rcp-native/src/lib.rs) |
| SFTP 会话与连接进程 | [connection.rs](../ext/rcp-native/src/connection.rs) |
| SFTP 目录浏览、文件及文件夹传输 | [sftp.rs](../ext/rcp-native/src/sftp.rs) |
| 下载暂存、覆盖保护与 Rex 传输 | [transfer.rs](../ext/rcp-native/src/transfer.rs) |
| 暂停、继续与任务标识 | [transfer_control.rs](../ext/rcp-native/src/transfer_control.rs) |
| 系统选择器与目录记忆 | [picker.rs](../ext/rcp-native/src/picker.rs)、[src/panel.ts](../src/panel.ts) |
| Rex 快捷键集成 | [shortcut.rs](../ext/rcp-native/src/shortcut.rs)、[rcp_ui.lua](../integration/rcp_ui.lua) |

修改 SFTP 会话时，参考 [NyaTerm 的会话管理](https://github.com/nyakang/nyaterm/blob/main/crates/nyaterm-files/src/sftp/session.rs)。本项目使用发布版 `russh-sftp`，由系统 OpenSSH 处理 SSH 配置、密钥、代理和跳板机。

修改传输逻辑时，保留以下行为：

- 单一 `ssh://` 地址的主机使用 SFTP。本机、非 SSH 主机和配置多个地址的主机使用 `rex cp`。
- 按主机复用 SFTP 会话，连接失效后在下次操作时重建。正常退出应用时关闭连接。
- 下载先写入目标位置所在卷的临时目录。完成后移入所选位置，覆盖前重新检查目标文件的大小和修改时间。
- SFTP 上传先写入远端临时目录，完成后用不覆盖目标的重命名操作发布。
- 暂停状态由原生任务控制器持有，通过 Tokio watch 在分块边界等待；恢复沿用打开的文件和偏移。界面在收到确认后显示已暂停。任务标识只控制匹配的活动任务，结束后不能影响后续任务。
- 使用 `rex cp` 上传时，检查后出现的同名项按 Rex 的覆盖语义处理。

修改界面时，遵循 [界面设计约定](../DESIGN.md)。

列表顶部的 `..` 入口参考 [NyaTerm 的上级目录行](https://github.com/nyakang/nyaterm/blob/ac33aac20cb5d780aa216b2a398e373b211a1b39/crates/nyaterm-file-browser-gpui/src/transfer_view/entry.rs#L26)，双击或按 Enter 进入，不计入文件数。

验证 SFTP 暂停和继续时，设置前述 `RCP_TEST_SERVER`、`RCP_TEST_SESSION` 和 `RCP_TEST_BLOCK`，运行：

```sh
cargo test --manifest-path ext/rcp-native/Cargo.toml remote_sftp_pause_resume_preserves_data_and_staging -- --ignored
```

该测试在远端 `/tmp` 独立目录内验证上传和下载暂停、目标发布与内容完整性，结束后清理测试文件。
