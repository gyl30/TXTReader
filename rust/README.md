# Rust 阅读器构建目标

从仓库根目录使用 Cargo。默认的 `txtreader` 使用 egui，其余每个界面是一个独立的工作区包，包名也是可执行文件名。所有包共享根目录的锁文件。只比较某个界面时，选中对应的包即可。

```sh
cargo run --locked -p txtreader -- "小说.txt"
cargo run --locked -p txtreader-iced -- "小说.txt"
cargo build --locked --release -p txtreader-cxx-qt
cargo +stable run --locked -p txtreader-gpui -- "小说.txt"
```

默认构建需要 Rust 1.94 或更新版本。GPUI 使用的宏要求 Rust 1.100，已用 1.101 验证。Linux 请准备 C 编译器、pkg-config、中文字体及可用的桌面环境。使用 rfd 的界面可通过 XDG Desktop Portal 选取文件。

## 目标和依赖

表中统计本次锁文件下直接、传递和构建依赖的外部 Rust 包，用包名和版本去重，包含共享核心的 44 个包。Win32 统计 Windows GNU x64，其余统计 Linux x64。系统库、内嵌的 C/C++ 代码和资源不计入数量。包数不能用来推算安装体积或内存占用。

| 界面 | `cargo build --locked -p` 后的包名 | 外部包 | 主要要求或差异 |
|---|---|---:|---|
| egui / eframe | `txtreader` | 203 | 默认使用 OpenGL。支持连续滚动、字体选择、字距、拖选复制和手动编码 |
| FLTK-rs | `txtreader-fltk` | 50 | CMake ≥ 3.28、C++ 编译器、X11、Xft、Xinerama、Xcursor 和 Fontconfig 开发包。行距影响分页，控件自行决定行高 |
| windows-rs | `txtreader-windows` | 55 | 仅 Windows，原生 Win32 和 RichEdit，支持字距。已交叉链接，未做 Windows 桌面实测 |
| libui | `txtreader-libui` | 72 | libclang、GTK 3 开发包。下拉列表导航，正文获得焦点后使用快捷键，搜索可用回车或按钮提交，规则用按钮提交，选取文本需切换模式 |
| CXX-Qt | `txtreader-cxx-qt` | 74 | Qt 6 Widgets、Svg、qmake6 和 C++ 编译器。Rust 管理阅读状态，C++ 创建 Qt 控件，支持字距、字体选择和系统托盘 |
| GTK4-rs | `txtreader-gtk4` | 95 | GTK 4 开发包。使用原生文本控件和字体选择器，支持字距 |
| Makepad | `txtreader-makepad` | 133 | Linux 需要 X11、Xcursor、ALSA 和 PulseAudio 开发包。提供隐藏工具栏和侧栏的专注模式 |
| winit 自绘 | `txtreader-winit` | 136 | softbuffer、tiny-skia 和 cosmic-text 软件绘制。支持字距，输入框仅有基本编辑操作，正文暂不支持拖选 |
| Iced | `txtreader-iced` | 176 | tiny-skia 软件渲染。搜索高亮期间正文不能拖选复制 |
| Floem | `txtreader-floem` | 277 | 使用 Vger，关闭默认代码编辑器功能。全屏用最大化和隐藏工具栏实现，高亮期间正文不能拖选复制 |
| Xilem | `txtreader-xilem` | 277 | Masonry 和 Vello，需要可用的 wgpu 图形后端。通过窗口事件处理阅读快捷键和拖放 |
| Slint | `txtreader-slint` | 332 | winit 后端和软件渲染器，支持字距，无需 Qt |
| Tauri | `txtreader-tauri` | 332 | Linux 需要 WebKitGTK 4.1 和 GTK 3 开发包。使用仓库内的 HTML、CSS、JS，支持字距，无需 Node 构建 |
| Dioxus | `txtreader-dioxus` | 362 | Linux 需要 WebKitGTK 4.1、GTK 3 和 libxdo 开发包。使用桌面 WebView，支持字距 |
| GPUI | `txtreader-gpui` | 444 | Linux 需要 Vulkan、XCB、xkbcommon 和 xkbcommon-x11。文件对话框使用 GPUI 自带接口 |

若只考虑 Linux 下的 Rust 包数，FLTK 最少。已有 Qt 6 环境且希望使用托盘和原生字体对话框时，可优先体验 CXX-Qt。只需要默认阅读器时，无需安装 Qt、GTK 或 WebKit 的开发包。

可在仓库根目录复算单个目标的包数，替换 `-p` 的参数即可。

```sh
cargo tree --locked --target x86_64-unknown-linux-gnu -p txtreader-fltk \
    -e normal,build --prefix none --format '{p}' |
    awk '!/^txtreader/ {print $1, $2}' | sort -u | wc -l
```

## 主题

15 个目标共用同一套主题和偏好设置。默认 egui 版在「排版」中直接选择主题。采用「主题」切换按钮的界面按下表顺序循环。每套主题分别记住上次选择的纸色。开启动态背景后，阅读区按当前纸色的明暗渐变，关闭后可再次切换纸色。

| 主题 | 配置标识 | 默认纸色 | 强调色 |
|---|---|---|---|
| 亮色 | `light` | 米黄 | `#7A5230` |
| 暗色 | `dark` | 炭黑 | `#D9A86C` |
| Windows XP | `xp` | 米白 | `#316AC5` |
| Mac OS X | `macos` | 云白 | `#2F6CC0` |

- **CXX-Qt** 直接编译仓库中的 Qt 主题、标题栏、窗口边框和图标代码，使用原有的 QSS 和资源文件。构建时需保留 `src/ui/`、`log.h` 和 `third/spdlog/include/`。
- **egui、winit、Tauri、Dioxus** 自绘标题栏，包括 XP 的蓝色渐变和 Mac OS X 的左侧三色窗口按钮。控件由各自的框架渲染。
- **FLTK、GTK4、libui、Makepad、Iced、Floem、Xilem、Slint、GPUI、Win32** 保留系统或框架标题栏，应用内控件和阅读区使用主题配色。libui 仅在 Linux 上为 GTK 3 控件着色，其他平台保留系统控件。Win32 的标题栏颜色受系统 DWM 支持情况影响。

旧版 Rust 配置中的暖色和亮色会迁移到亮色，夜间模式迁移到暗色，原纸色保留在迁移后的主题中。各目标通过 `txtreader-rust/history.json` 共享设置。切换构建目标前，请先退出当前实例以保存设置。

主题定义位于 [core/src/theme.rs](core/src/theme.rs)，测试会比对 C++ 的主题名称、主色和默认纸色。修改 Qt 应用图标后，可用 `sh rust/core/src/theme/icons/render.sh` 更新 32×32 RGBA 图标。该维护脚本使用 rsvg-convert 和 ImageMagick，正常 Cargo 构建直接读取已生成的图标。

## 界面操作

- 默认 egui 版在「打开」菜单中列出最近阅读，按 `/` 打开独立的查找栏。按 `F5` 开始滚动后会显示暂停按钮和速度滑块。
- 其他目标使用共享的 [操作定义](core/src/commands.rs)。目录、书签和搜索结果每组最多 200 项。超过一组时显示分组导航，首尾不可用的方向会禁用。
- 清空最近阅读会显示实际影响条数。使用内联确认的界面需要再次点击「确认清空」，可用 `Esc` 取消。书签列表中的删除操作只处理当前页选中的书签。egui 还可在正文右键菜单中添加或删除所在行的书签。
- 正文和列表分别记录内容版本，翻页不会重建未变的列表，动态纸色变化也无需重新计算分页。各框架自行处理布局、键盘焦点和绘制。

## 与 C++ 版对照

所有 Rust 目标支持打开本地文件、自动识别编码、目录及自定义章节规则、全文查找和前后跳转、书签、最近阅读、恢复进度、字号、行距、正文宽度、自动滚动、10 种纸色和动态背景。快捷键见[主说明](../README.md#快捷键)。同一本书的进度以规范化文本中的 UTF-8 字节位置保存。清空最近阅读会保留当前书籍和已保存的进度与书签。

- `core/` 负责文件读取、解码、分章、搜索和记录。默认 egui 使用 `viewport.rs` 中的实际字形测量做连续滚动。其余 14 个目标使用 `Desktop` 处理操作，按窗口大小、字宽和行高估算可见范围，再用各框架的控件或绘图接口渲染。各版换行、页尾留白、自动滚动步长和 C++ 存在差异。
- egui 按正文区实际高度和排版行高翻页。若页尾只显示了一行的一部分，下一页从这一行开始。滚轮、触摸和自动滚动按像素移动。
- 翻页和回翻使用相同的 UTF-8 分段边界。改变窗口宽度或字号时，原来定位的文字会保留在顶部行内。按 `End` 或拖动进度条到末尾后，调整窗口大小仍能看到书尾。手动向上滚动后解除书尾定位。
- 搜索跳转会尽量将当前匹配放在阅读区中间。分页界面按估算行高和字宽定位，实际换行可能影响居中效果。调整字号或窗口大小后，切换书签会检查整行内已有的书签。
- 窗口标题和最近阅读尝试还原因 Latin-1、Windows-1252、CP437、CP850 或 GB18030 误读而显示乱码的中文书名。文件读取、进度和书签始终使用原路径。已经丢失的字符无法还原。
- egui、GTK4、CXX-Qt、Makepad 和 Xilem 的正文区分别标出当前匹配和其他匹配，支持跨行高亮和拖选复制。按 `Esc` 收起查找栏后仍可用 `n` 和 `Shift+N` 前后跳转。点击查找栏的关闭按钮会清除结果。
- egui 和 GTK4 共用正文字体偏好。在 GTK4 的「排版」中点击「字体」可预览并选择字体，点击「自动选择」恢复默认。字号单独调节。CXX-Qt 的字体由 Qt 单独保存。
- Makepad、FLTK、libui、Iced、Floem、GPUI 未提供独立字距调节。
- Rust 目标中只有 CXX-Qt 接入系统托盘。检测到托盘时关闭窗口会隐藏，使用托盘菜单退出。Rust 与 C++ 各自保存记录，Rust 不会导入 Qt 旧进度。
- Linux 下的 14 个界面用虚拟 X11 桌面验证过四套主题、中文阅读和主要操作。不同平台的输入法、多屏缩放和窗口管理器行为仍需在对应系统验证。

## 验证

```sh
cargo fmt --all --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked -p txtreader-iced --all-targets -- -D warnings
cargo +stable test --locked -p txtreader-gpui
```

默认测试覆盖共享核心和 egui。仓库的 Rust 工作流支持手动触发所有界面分组构建。按包单独构建可以检查各目标是否遗漏依赖。Tauri 和 Dioxus 需选择兼容同一 Wry 版本的依赖，更新锁文件后应分别验证两个目标。
