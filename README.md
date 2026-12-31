# KVM Lite · macOS ARM64 / Windows x64

**这是基于 [Oink v0.3.7](https://github.com/oinkvm/oink/releases/tag/v0.3.7) 的独立修改版。** 源码基线为 `3e663a6`。本分支交付 Apple 芯片 Mac 客户端与 Windows x64 便携版。目标组合为 macOS 14.2 及以上系统与 Windows 11 x64。开发测试覆盖协议和输入路由，仍需实体键盘、Windows 电脑和音频设备验收。

## Windows x64 便携版

解压 KVM-Lite-Windows-x64.zip，退出原版托盘程序后，完整放入 `C:\Program Files\KVM-Lite`，运行 `KVM-Lite.exe` 并确认系统管理员授权。不要覆盖原版程序。需要 Edge WebView2 Runtime。请保留文件名以便开机启动。使用独立的 `%LOCALAPPDATA%\KVM Lite` 数据目录。登录自启开关使用当前用户的最高权限计划任务 `KVM Lite - 用户名`，仅在标准安装位置可用。升级 Lite 时原有配对与自定义映射继续使用。

此版本使用当前用户桌面的键鼠接口，不安装或依赖原版系统服务。无法控制登录前、锁屏、UAC 安全桌面。仅与可信设备配对，远端可操作当前桌面的管理员窗口。关闭窗口仍可从托盘操作，选择退出才会停止共享。回退前请先关闭精简版的开机启动并退出。

在 Windows x64 的 Visual Studio C++、Windows SDK、Rust 1.99.0 MSVC、CMake、Node、Python 3.10+ 环境中，使用 PowerShell 执行下列命令。也可手动运行 [Windows Lite 构建工作流](.github/workflows/windows-lite.yml)，选择 build 生成便携包或 check 检查测试目标。

```powershell
npm ci
npm run build -w apps/oink
$env:CMAKE_POLICY_VERSION_MINIMUM = '3.5'
$env:CARGO_PROFILE_RELEASE_LTO = 'off'
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '16'
$env:CARGO_PROFILE_RELEASE_STRIP = 'symbols'
cargo build --locked --release -p oink-ui --features custom-protocol --bin oink
python packaging/windows/bundle-lite.py target/release/oink.exe target/portable
```

## Mac 端使用

1. 退出原版 Oink，避免两个后台同时处理键鼠。解压后把 KVM Lite.app 放到应用程序目录。自行构建的应用使用本地临时签名，未经 Apple 公证。
2. 打开 KVM Lite，按需授权辅助功能、输入监控与本地网络。应用使用独立的数据目录 `~/Library/Application Support/KVM Lite`。需要重新配对，原应用的数据不会自动迁移。
3. 在设备列表中添加 Windows 主机。没有屏幕排列画布时，可在快捷键中设置跳转至各台设备。键鼠设置保留全局指针增益。
4. 进入「设置 → 键鼠 → Windows 按键映射」。每次修改直接保存。关闭页面再打开可查看当前映射。

| macOS 交给程序的键 | Windows 默认目标 |
| --- | --- |
| 左、右 Command | 左、右 Ctrl |
| 左、右 Option | 左、右 Win |
| 左、右 Control | 左、右 Alt |
| Delete ⌫ | Backspace |
| Fn + Delete ⌦ | Delete |

修饰键按左右侧分别写入 HID 表。选择已占用的 Ctrl、Win、Alt 或另一种删除键会交换两项。保留 Shift、Caps Lock 短按与长按、可选 Fn。旧自定义表只补缺少的右侧映射，保留已有的右侧例外，修改对应项后再同步。旧协议中的预设枚举用于兼容。滚轮方向单独保存。

如果系统或改键工具已把物理键变成另一种修饰键，应用会收到转换后的键。先确认 Windows 端屏幕键盘看到的结果，再调整对应项。推荐分别检查左右键、Ctrl+C/V、Alt+Tab、Win+E、两种删除键，以及按住修饰键跨设备再松手。退出后重新打开并验证保存结果。

## 裁剪范围

- 首页只显示设备列表。移除画布、壁纸、布局方案、修改系统排列、分屏增益、尾迹、赞助和项目链接。设备间仅靠快捷键跳转。保留同机多屏定位需要的几何数据、设备管理及实时延迟数值。
- 移除跨机剪贴板、文件拖放、文件提供服务、粘贴为文件扩展、自动解锁、保持常亮、退出确认、长按 Esc、屏蔽名单管理、外观和通知级别设置。保留拒绝配对、授权检查和必要的状态提示。
- 快捷键保留输入禁用恢复、指针锁定逃脱、跳转到指定设备。只保留系统声音传输，移除麦克风采集、转发、虚拟设备和授权。指针锁定逃脱键不会跳到另一台设备。Windows 新配置默认关闭模拟 Mac 滚动。
- 去除应用内更新、卸载、重新欢迎、诊断包、崩溃及性能上报、延迟和音频历史图表。保留本地日志级别及容量限制。升级与回退由用户手动换包。
- 为兼容 v1，保留必需的协议编号、消息定义、配置字段和拒绝不支持操作的逻辑。v1 协商要求保留 `oink.clipboard/1` 基础标记，Mac 客户端没有注册剪贴板同步服务。Windows 服务专用的维护和校验源码不进入 Mac 应用。Windows 便携包仅包含用户桌面程序和说明、许可证文件。

## macOS 构建和测试

在 Apple 芯片 Mac 上使用 Xcode 命令行工具、CMake、Rust 1.99.0、Node/npm 和 Python 3。前端沿用 package-lock.json，从仓库根目录执行下列命令。打包时使用新的输出目录。

```sh
npm ci
npm run build -w apps/oink
CARGO_PROFILE_RELEASE_STRIP=symbols cargo build --locked --release \
  -p oink-ui -p oink-agent --features oink-ui/custom-protocol --bin oink --bin oink-backend
bash packaging/macos/package-lite.sh target/lite
python3 build-support/macos_launch_smoke.py 'target/lite/KVM Lite.app/Contents/MacOS/oink-backend'
npm run licenses:check
npm test -w apps/oink
npm run test:slow -w apps/oink
cargo test --locked -p oink-foundation -p oink-display -p oink-routing -p oink-autostart -p oink-agent -p oink-ui --lib -- --test-threads=3
cargo test --locked -p oink-agent --test remote_api --test input_permissions --test pairing_nodes --test planned_exit
```

启动检查使用全新临时目录、回环端口和无桌面输入的后端。它检查 AppKit、IPC 就绪和正常退出，不涉及真实键鼠接管。

## Source and notices

KVM Lite is an independently modified macOS and Windows client derived from Oink. The original authors do not maintain this fork. The default Mac-to-Windows mapping mirrors both modifier sides. The compact client retains input and audio while removing clipboard and file sharing, layout editing, telemetry, in-app updates and history charts. The Windows build requests administrator rights on the interactive desktop without a service. Device switching is hotkey-only. Only system output audio is shared.

See [privacy](PRIVACY.md), [NOTICE](NOTICE), [GPL-3.0-only](LICENSE), [additional terms](LICENSE-ADDITIONAL-TERMS.md) and [third-party notices](THIRD_PARTY_LICENSES.md). The retained upstream inventory includes components omitted from this smaller package.
