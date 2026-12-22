# QDirLite

基于 Rust + [windui](https://crates.io/crates/windui) 的轻量级 Windows 双栏多标签文件管理器，参考 Q-Dir 的使用习惯，界面完全由 windui 原生渲染，不使用 WebView / Electron。

![QDirLite 界面截图](assets/screenshot.png)

## 功能

- 左右双栏，每栏独立多标签、独立前进 / 后退 / 上一级 / 刷新历史。
- 标签自动换行多行显示，宽度随标题自适应（88–190 px）。
- 标签页可拖动排序：按住任意标签页左右拖动，显示蓝色插入位置指示条，松手后新顺序自动保存；支持多行标签跨行拖动，拖出标签栏上下范围松手则取消。
- 自动刷新：窗口重新获得焦点时刷新左右两栏当前标签页，切换标签页时也会重新读取该目录；保留原选中项与滚动位置。
- 磁盘下拉菜单、地址栏导航、虚拟「此电脑」视图、隐藏文件切换（`Ctrl+H`）。
- 文件操作：重命名（`F2`）、新建文件夹（`Ctrl+Shift+N`）、复制 / 剪切 / 粘贴（`Ctrl+C/X/V`）、移到回收站（`Delete`）、打开（`Enter`/双击）。
- 右键菜单：打开、在新标签页打开、在资源管理器中打开 / 显示并选中、查看属性、复制路径、复制所在目录。
- 文件菜单可切换「开机自启动」（写入当前用户 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`，无需管理员权限）。
- 列排序（名称 / 类型 / 修改日期 / 大小）、键位帮助、关于对话框。
- 状态栏显示当前栏、标签数、项目数、操作反馈、实时内存占用与 windui 版本。
- 支持导入 / 导出 Q-Dir 12.28 格式的 `.qdr` 配置（UTF-16LE + BOM，`Folder1...` / `Folder2...` 百分号 PIDL）。
  - 导入兼容标准「此电脑 + 盘符 + 目录」PIDL，也兼容 Shell 对重定向桌面 / 下载目录返回的 Known Folder 根 GUID。
- 无控制台窗口：使用 Windows GUI 子系统编译（`windows_subsystem = "windows"`），启动时不会附带终端 / conhost 进程。
- 程序图标使用多尺寸 `app.ico` 资源，同时设置窗口图标。

## 内存优化

- 标题栏 / 关于图标使用预缩放的 64 px PNG，窗口图标使用 256 px PNG，避免每次构建界面都解码 1024 px 大图造成堆内存膨胀。
- vendor 了 windui 0.40.0 并修改软件光栅后端 `SkiaBackend`：去掉与 `pixmap` 等大的第二份整窗 `upload` 缓冲，改为呈现前就地把待上传行交换成 BGRA、上传后换回 RGBA。
- 关闭了未使用的 `d2d` feature，默认使用软件光栅后端。

在高 DPI 测试环境、1160×720 逻辑窗口下实测私有提交内存约 17 MB（优化前约 43 MB），软件光栅模式状态栏约 11 MB。

## 快捷键

| 快捷键 | 功能 |
| --- | --- |
| `Ctrl+T` / `Ctrl+W` | 新建 / 关闭标签页 |
| `F6` | 切换活动栏 |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | 复制 / 剪切 / 粘贴 |
| `Delete` / `F2` | 移到回收站 / 重命名 |
| `Ctrl+Shift+N` / `F5` | 新建文件夹 / 刷新 |
| `Ctrl+H` | 显示 / 隐藏隐藏文件 |
| `Enter` / 双击 / `Backspace` | 打开 / 返回上一级 |
| 方向键 / `Home` / `End` / `PageUp` / `PageDown` | 列表移动 |
| 标签栏 `+` | 新建标签页 |
| 拖动标签页 | 调整标签页顺序（自动保存） |

## 构建

要求：Windows 10/11、Rust stable（MSVC 工具链）。

```powershell
cargo build --release
# 产物：target\release\qdir-lite-windui.exe
cargo test --release   # 运行 .qdr 解析 / 导出回环测试
```

`app.res` 是预先用 `rc.exe` 编译好的图标资源，`build.rs` 负责把它链接进 exe；`app.manifest`（Per-Monitor V2 DPI 感知、Common Controls v6）通过 `/MANIFEST:EMBED` + `/MANIFESTINPUT` 嵌入。修改 `app.rc` / 图标后可重新执行 `rc /fo app.res app.rc` 再构建。

`Cargo.toml` 通过 `windui = { path = "vendor/windui", ... }` 使用本地 vendored 的 windui 0.40.0（MIT OR Apache-2.0），其中仅 `src/platform/win32/mod.rs` 的 `SkiaBackend` 做了单缓冲优化，其余不变。

## 启动顺序

1. 读取自身状态文件（`%APPDATA%\QDirLiteWindUI\state.txt`）。
2. 读取默认 `.qdr` 配置：环境变量 `QDIRLITE_DEFAULT_QDR` 指定的文件，否则读取 `%USERPROFILE%\Documents\QDirLite.qdr`。
3. 读取旧版状态文件（`%APPDATA%\QDirLite\state.txt`）→ 默认目录。

## 目录结构

- `src/main.rs` — 窗口、顶栏 / 菜单、面板、对话框、快捷键、通道与对话框回调
- `src/model.rs` — 双栏多标签模型、导航历史、文件操作与 Q-Dir 状态应用
- `src/widgets.rs` — windui 控件：文件面板、标签栏、导航行、状态栏、行 / 列头、对话框面板
- `src/qdr.rs` — `.qdr` 解析 / 导出、状态文件持久化与单元测试
- `src/listing.rs` — 目录读取、文件类型 / 大小 / 时间格式化
- `src/sys.rs` — 系统目录、磁盘、回收站、剪贴板、文件图标等 Win32 封装
- `src/util.rs` — 路径 / 时间 / 文件操作辅助
- `app.ico` / `app-icon.png` / `app-icon-256.png` / `app-icon-64.png` / `app.res` / `app.manifest` — 图标与资源
- `vendor/windui/` — vendored windui 0.40.0（含单缓冲软件光栅补丁，保留上游 MIT / Apache-2.0 许可）
- `assets/screenshot.png` — 使用演示目录渲染的界面截图（不包含真实个人路径）

## 开发说明

- **Harness 框架**：本项目在豆包办公模式（Doubao Work）的 Agent Harness 中开发完成。由单一主 Agent 驱动本地工具调用循环，使用文件读写、PowerShell 命令执行、Cargo 构建与单元测试、界面截图验证等能力；构建和测试均在本地 Windows 环境执行。
- **使用模型**：DeepSeek v4.1 flash 1214，用于代码生成、问题分析与文档编写。

## 测试记录

- `cargo test --release`：`.qdr` 解析 / 导出回环测试全部通过。
- 导出的 `.qdr` 已用 Q-Dir 12.28 实际打开验证，左右栏标签页可正常还原。
- 交互回归：标签切换 / 新建 / 关闭、地址栏导航与前进后退、上移、磁盘菜单、右键菜单、列头排序、此电脑、隐藏文件、重命名、新建文件夹、复制 / 剪切 / 粘贴、回收站删除、关于 / 快捷键 / 新建文件夹对话框、`Escape` 关闭均通过。
- 自动刷新：窗口重新获得焦点时刷新左右当前标签页，切换标签页时重新读取对应目录，保留选中项与滚动位置。
- 开机自启动：`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 的写入、检测、删除回环测试通过（测试后已清理注册表项）。
- 右键新增「在资源管理器中打开 / 显示并选中」「查看属性」；打开普通文件改为在事件分发结束后延时调用 Shell，避免消息泵重入导致卡死。
- 标签拖动排序：隔离状态文件下用 `--drag` 合成拖拽，左栏 4 个标签页依次拖到第 2 位、末位后，新顺序与活动标签索引正确写入 `state.txt`；拖出标签栏范围松手不改变顺序；截图冒烟测试通过。
- 右键「复制路径」「复制所在目录」：隔离环境实测复制文件/文件夹完整路径与所在目录路径到剪贴板均正确，驱动器根目录不显示「复制所在目录」；路径计算单元测试通过。

## 作者

- HCLEMINI
- 豆包（Doubao）
- DeepSeek

## 许可

本项目使用 MIT License，详见 [LICENSE](LICENSE)。`vendor/windui` 保留其原有 MIT / Apache-2.0 许可。