# Rust 阅读器构建目标

从仓库根目录使用 Cargo。默认的 `txtreader` 使用 egui，其余每个界面是一个独立的工作区包，包名也是可执行文件名。所有包共享根目录的锁文件。只比较某个界面时，选中对应的包即可。

```sh
cargo run --locked -p txtreader -- "小说.txt"
cargo run --locked -p txtreader-iced -- "小说.txt"
cargo build --locked --release -p txtreader-fltk
cargo +stable run --locked -p txtreader-gpui -- "小说.txt"
```

默认构建需要 Rust 1.94 或更新版本。GPUI 使用的宏要求 Rust 1.100，已用 1.101 验证。Linux 请准备 C 编译器、pkg-config、中文字体及可用的桌面环境。使用 rfd 的界面可通过 XDG Desktop Portal 选取文件。

## 目标和依赖

表中统计本次锁文件下直接、传递和构建依赖的外部 Rust 包，用包名和版本去重，按默认特性统计，其中 Linux 共享核心单独构建时有 93 个包。Win32 统计 Windows GNU x64，其余统计 Linux x64。系统库、内嵌的 C/C++ 代码和资源不计入数量。包数不能用来推算安装体积或内存占用。

| 界面 | `cargo build --locked -p` 后的包名 | 外部包 | 主要要求或差异 |
|---|---|---:|---|
| egui / eframe | `txtreader` | 272 | 默认使用 OpenGL。支持连续滚动、字体选择、字距、拖选复制和手动编码 |
| FLTK-rs | `txtreader-fltk` | 141 | CMake ≥ 3.28、C++ 编译器、X11、Xft、Xinerama、Xcursor 和 Fontconfig 开发包。行距影响分页，控件自行决定行高 |
| windows-rs | `txtreader-windows` | 97 | 仅 Windows，原生 Win32 和 RichEdit，支持字距、系统字体对话框和原生托盘。已交叉链接，未做 Windows 桌面实测 |
| libui | `txtreader-libui` | 158 | libclang、GTK 3 开发包。侧栏列表导航，Linux 使用 GTK 3 按钮和回车搜索，其他平台使用文字按钮和即时搜索 |
| GTK4-rs | `txtreader-gtk4` | 169 | GTK 4 开发包。使用原生文本控件和字体选择器，支持字距 |
| Makepad | `txtreader-makepad` | 216 | Linux 需要 X11、Xcursor、ALSA 和 PulseAudio 开发包。X11 下支持全屏，其他平台仅隐藏工具栏和状态栏 |
| winit 自绘 | `txtreader-winit` | 219 | softbuffer、tiny-skia 和 cosmic-text 软件绘制。支持字距，输入框仅有基本编辑操作，正文支持拖选和复制 |
| Iced | `txtreader-iced` | 252 | tiny-skia 软件渲染。按排版位置识别右键点击行 |
| Floem | `txtreader-floem` | 324 | 使用 Vger，关闭默认代码编辑器功能。支持拖选复制。X11 下支持全屏，其他平台用最大化代替全屏 |
| Xilem | `txtreader-xilem` | 310 | Masonry 和 Vello，需要可用的 wgpu 图形后端。通过窗口事件处理阅读快捷键和拖放 |
| Slint | `txtreader-slint` | 353 | winit 后端和软件渲染器，支持字距，无需 Qt |
| Tauri | `txtreader-tauri` | 374 | Linux 需要 WebKitGTK 4.1 和 GTK 3 开发包。使用仓库内的 HTML、CSS、JS，支持字距，无需 Node 构建 |
| Dioxus | `txtreader-dioxus` | 400 | Linux 需要 WebKitGTK 4.1、GTK 3 和 libxdo 开发包。使用桌面 WebView，支持字距 |
| GPUI | `txtreader-gpui` | 457 | Linux 需要 Vulkan、XCB、xkbcommon 和 xkbcommon-x11。文件对话框使用 rfd 的异步接口 |

按表中统计，Linux 上 FLTK 引入的外部 Rust 包最少，其次是 libui。只需要默认阅读器时，无需安装 Qt、GTK 或 WebKit 的开发包。

可在仓库根目录复算单个目标的包数，替换 `-p` 的参数即可。

```sh
cargo tree --locked --target x86_64-unknown-linux-gnu -p txtreader-fltk \
    -e normal,build --prefix none --format '{p}' |
    awk '!/^txtreader/ {print $1, $2}' | sort -u | wc -l
```

## 主题

14 个目标共用同一套主题和偏好设置。启动和运行时通过 `mundy` 读取系统配色偏好。只有「暗色」属于夜间主题，「亮色」、Windows XP 和 Mac OS X 都属于日间主题。系统开启夜间模式时保存当前日间主题，切回日间后恢复它。夜间关闭阅读器，再次启动时也能恢复。手动切换立即生效，直到系统配色再次变化或重启阅读器。

Linux 通过 XDG Desktop Portal 的 `org.freedesktop.appearance` 获取配色偏好。系统从暗色切回默认时，也会恢复之前的日间主题。

点击「切换主题」或按 `Ctrl+T` 按下表顺序循环。每套主题分别记住上次选择的纸色。开启动态背景后，浅色纸采用米黄的文字和查找配色，深色纸采用炭黑的配色。其他匹配项的底色随纸色渐变。关闭后恢复原纸色，同一窗口再次开启时从上次渐变所在的色段开始。

| 主题 | 配置标识 | 默认纸色 | 强调色 |
|---|---|---|---|
| 亮色 | `light` | 米黄 | `#7A5230` |
| 暗色 | `dark` | 炭黑 | `#D9A86C` |
| Windows XP | `xp` | 米白 | `#316AC5` |
| Mac OS X | `macos` | 云白 | `#2F6CC0` |

- 各桌面界面使用主题标题栏。XP 显示蓝色渐变，Mac OS X 将三色窗口按钮放在左侧。GTK4 使用主题化的 HeaderBar，其他框架自行绘制。字体、窗口阴影、系统缩放和边框随平台而异。
- libui 在 Linux 上通过 GTK 3 设置窗口和控件样式，其他平台使用系统控件。Makepad 的主题标题栏仅适用于 Linux X11。

旧版 Rust 配置中的暖色和亮色会迁移到亮色，夜间模式迁移到暗色，原纸色保留在迁移后的主题中。各目标通过 `txtreader-rust/history.json` 共享设置。切换构建目标前，请先退出当前实例以保存设置。

主题定义位于 [core/src/theme.rs](core/src/theme.rs)，测试会比对 C++ 的主题名称、主色和默认纸色。修改 Qt 应用图标后，可用 `sh rust/core/src/theme/icons/render.sh` 更新 32×32 RGBA 图标。该维护脚本使用 rsvg-convert 和 ImageMagick，正常 Cargo 构建直接读取已生成的图标。

## 界面操作

排版会跳过空白段，去掉段落首尾的空格。搜索、书签和阅读记录仍使用原文位置。

新配置按 96 DPI 将 C++ 的 38 磅换算为约 51 个逻辑像素，默认行距 1.5 倍。阅读区默认使用可用宽度，保留历史配置中手动设置的行宽。正文优先使用细体，章节标题采用常规字重。字体缺少对应字重时由后端回退。标题和正文首行都缩进两个汉字，段落换行后的续行不重复缩进。

[共享工具栏](core/src/toolbar.rs) 定义了 18 个操作。默认窗口宽度 1024，目标最小尺寸 720 × 430。搜索框放在「切换主题」和「上一个」之间。宽度不足时整排切换成 SVG 图标，拉宽后恢复文字。「动态背景」开启时高亮，此时不能手动切换背景。点击「设置字体」后由各界面提供系统选择器、字体列表或名称输入框。

按 `[[` 和 `]]` 切换章节，按 `M` 切换当前行的书签，按 `'` 打开书签列表，按 `Ctrl+R` 编辑章节规则，按 `Ctrl+P` 切换全屏。普通目录隐藏标签，查看书签或搜索结果时显示。

删除书签后，5 秒内按 `Ctrl+Z`（macOS 上按 `⌘Z`）可恢复最近删除的一条书签，正文停在原处。下一次增删书签、重新打开文件或换书后，上一次撤销机会失效。编辑文字时，这个快捷键留给输入框。

默认 egui 版将鼠标移到正文右侧的进度条上，即可预览目标百分比和章节名。拖动时正文跟随移动。目录只在当前章超出可见范围时滚动。手动滚离当前章后，可以自由浏览目录，滚回当前章或重新打开目录即可恢复跟随。

libui 的图标模式仅适用于 Linux。Makepad 的最小窗口尺寸由 X11 窗口管理器执行，Floem 在尺寸变化后校正过小的窗口。

全屏保留侧栏的开关状态，隐藏工具栏和状态栏。按 `/` 临时展开工具栏并聚焦查找框，按回车提交或按 `Esc` 收起后仍处于全屏。再次按 `Esc` 退出全屏。在查找栏输入时仍可按 `Ctrl+P` 切换全屏。切换全屏会把焦点移回正文。清空查找内容会立即移除高亮，可直接输入新关键词。要删除书签，请先按单引号重新聚焦书签列表，再按 `Delete`。

- 默认 egui 版打开「设置字体」时定位到当前字体。可按磅调整字号，输入名称筛选字体，按回车应用第一项或按 `Esc` 关闭。按 `/` 聚焦搜索框，按 `Esc` 返回正文后仍可用 `n` 和 `Shift+N` 切换结果。搜索结果超过 10 万项时，每 10 万项分为一组。切组只浏览列表，点击结果才跳转，快捷键可跨组跳转。按 `F5` 开始或暂停滚动，暂停时也可点击「减速」和「加速」。
- 自动滚动默认每 60 毫秒移动 1 像素。每次调速改变 1 毫秒，最快每 3 毫秒移动 1 像素。已有配置保留原速度。手动滚动、翻页或跳转到匹配结果时会暂停自动滚动。调速不会自动开始或暂停滚动。
- 其他目标使用共享的 [操作定义](core/src/commands.rs)。目录、书签和搜索结果每组最多 200 项。超过一组时显示分组导航，首尾不可用的方向会禁用。手动切到其他目录组后，翻正文会保留正在浏览的组。切回当前章所在组或重新打开目录可恢复跟随。
- 双键跳转 `gg`、`[[` 和 `]]` 等待下一次按键。按错第二键会取消跳转，该键不会再触发阅读操作。例如依次按 `g`、`m` 不会添加书签。
- 点击「最近」弹出文件列表，按 `Esc` 取消，保持原来的侧栏和正文宽度。libui 在非 Linux 系统上沿用侧栏列表。拖动目录与正文之间的分隔条调整宽度，侧栏和正文各保留至少 160 个逻辑像素，侧栏可以超过窗口宽度的一半。停止拖动 500 毫秒后保存。
- 清空最近阅读会显示实际影响条数。使用内联确认的界面需要再次点击「确认清空」，可用 `Esc` 取消。右键书签操作使用点击行，`M` 使用阅读区顶行。
- 书签分两行显示章名和摘录。悬停可查看进度，右键可直接删除该行，正文位置不变。搜索结果的提示包含章名。libui 的右键菜单和详细提示需要 GTK 3。
- 正文和列表分别记录内容版本，翻页不会重建未变的列表，动态纸色变化也无需重新计算分页。各框架自行处理布局、键盘焦点和绘制。

## 与 C++ 版对照

所有 Rust 目标支持打开本地文件、自动识别编码、目录及自定义章节规则、全文查找和前后跳转、书签、最近阅读、恢复进度、字号、行距、自动滚动、10 种纸色和动态背景。快捷键见[主说明](../README.md#快捷键)。同一本书的进度以规范化文本中的 UTF-8 字节位置保存。确认清空后移除列表中全部条目，当前书可以继续阅读。再次打开会恢复进度和书签。打开已不存在的文件时会移除对应条目，其他读取错误不会移除条目。打开空文件或非文本文件时会清除旧正文并返回欢迎页。重新选择编码失败时保留原书。13 个 Linux 前端均可从欢迎页或正文区拖入本地文件。拖放仅接受以 `.txt` 结尾的路径，忽略后缀大小写。文件对话框和命令行打开不受此限制。

- `core/` 负责文件读取、解码、分章、搜索和记录。默认 egui 使用 `viewport.rs` 中的实际字形测量做连续滚动。其余 13 个目标使用 `Desktop` 处理操作，按窗口大小预取文本，各界面回报首个未完整显示的行在当前页面中的 UTF-8 偏移。核心将它换算为原文位置，用于向下翻页。向上翻页优先恢复实际看过的页首。自动滚动按像素移动，跨行时更新正文。不同框架的实际字形测量、换行和页尾留白仍有差异。
- egui 按正文区实际高度和排版行高翻页。若页尾只显示了一行的一部分，下一页从这一行开始。滚轮、触摸和自动滚动按像素移动。
- winit、Iced、GPUI 和 Makepad 收到精确滚动事件时，正文保留不足一行的位移，单次最多移动一屏。普通滚轮保持原有行距。部分后端只提供滚轮行数，例如 X11 下的 GPUI。
- 翻页和回翻使用相同的 UTF-8 分段边界。改变窗口宽度或字号时，原来定位的文字会保留在顶部行内。按 `End` 到末尾后，调整窗口大小仍能看到书尾。手动向上滚动后解除书尾定位。
- 搜索跳转会尽量将当前匹配放在阅读区中间。分页界面先按行高和字宽定位。实际换行遮住命中时，会重新定位到命中处。调整字号或窗口大小后，切换书签会检查整行内已有的书签。
- 欢迎页标题为「TXT 小说阅读器」。打开书籍后，标题只去掉最后一个扩展名，例如「三体.第一部.TXT」显示为「三体.第一部」。最近阅读保留完整文件名。
- 窗口标题和最近阅读尝试还原因 Latin-1、Windows-1252、CP437、CP850 或 GB18030 误读而显示乱码的中文书名。文件读取、进度和书签始终使用原路径。已经丢失的字符无法还原。
- 进度百分比保留两位小数，按顶行之前的 UTF-16 代码单元数计算。翻至末页后百分比仍反映顶行的位置。
- 打开文件在后台解码和分章。正文达到 256 KiB 时，全文查找也在后台执行。连续提交只采用最后一次请求的结果。按 `Esc` 返回正文后仍可用 `n` 和 `Shift+N` 前后跳转，清空搜索框可清除结果。浏览其他查找结果组时，正文翻页和切章会保留正在浏览的组。按 `n` 或 `Shift+N` 后，列表跟随新的匹配位置。
- 欢迎页也可以按 `Ctrl+R` 设置新书的默认章节规则。通过文件对话框、命令行或拖放打开时，使用当前规则。从「最近」或欢迎页的历史列表打开时，恢复该书保存的规则。规则编辑框会显示当前表达式，留空或未改动时保留原设置。修改规则后在后台重新读取原文件，能读到外部追加的章节。重读失败时保留原书和规则。成功分章后，阅读器会清空旧搜索、停止自动滚动并显示新目录。规则未变或校验失败时保留原状态。已保存的规则无效时，恢复自动识别。支持同一行多次匹配、跨行匹配、近邻去重和前后查找。自定义规则中的 `\d`、`\w`、`\s` 和单词边界默认按 ASCII 匹配，可在规则开头写 `(*UCP)` 启用 Unicode 属性。支持 POSIX 字符类、占有量词、八进制和十六进制转义、`\h`、`\v`、`\Q…\E` 和常用字素簇匹配 `\X`。可用 `\x{4E00}` 表示「一」，Qt 不接受 `\u4E00` 这种转义。Rust 保留匹配次数和回溯上限，部分 Qt 正则扩展语法不可用。新输入的 Unicode 属性名按 Qt 6.2.4（PCRE2 10.39）校验，区分大小写。请用 `\p{Han}` 匹配汉字。重新打开书籍时仍兼容旧版 Rust 已保存的 `\p{IsHan}`、`\p{sc:Han}` 等别名。
- 章节索引保留完整标题。自定义规则可能匹配整本书，因此目录、书签和状态栏的单个章名最多复制 4096 个 UTF-8 字节，截取时保留完整字符。
- 自动解码支持 ISO-2022-JP、ISO-2022-KR 和 HZ-GB-2312。七位文本无法按对应编码完整解码时保留原文。章节的首个非空段落超过 60 个 UTF-16 代码单元时，按正文样式显示，仍保留目录项。
- 进度和书签优先按完整正文摘要恢复，改名和末尾追加章节仍可续读。同路径的小幅修订会比对分散在正文中的片段摘要，尝试校正插入或删减文字后的偏移。记录不保存正文片段。多处改写可能导致定位偏差，无法确认是同一本书时保留原记录并从书首打开。旧配置首次打开未改动的原书后会补充片段摘要。
- 书籍、书签和进度仍以规范化正文的 UTF-8 字节偏移存储。Rust 不会导入 Qt 旧记录。短文本和无 BOM 的 UTF-16 可能存在编码歧义，默认 egui 版可右键点击底栏章节名，选择编码后重新打开。
- 各目标可调整字体和字距。没有原生字距属性的控件在显示时按字素簇插入间隔，宽度为近似值。阅读记录和复制操作使用原文偏移。

## 系统托盘

Win32 使用 Windows 原生托盘接口。其余桌面目标默认开启 `tray`，在 Linux 上使用 `ksni`。如果要省去托盘依赖，构建时传入 `--no-default-features`。

```sh
cargo run --locked -p txtreader -- "小说.txt"
cargo build --locked -p txtreader-gtk4 --no-default-features
```

检测到托盘服务时关闭窗口会隐藏，点击图标恢复，菜单中的「退出」结束程序。未检测到服务时正常关闭。使用 winit 隐藏窗口的目标在 Wayland 会话中禁用此功能。

GPUI 在空闲时停止阅读器和托盘的定时轮询。托盘和系统配色变化由事件唤醒。自动滚动、动态背景和待处理的后台任务仍会触发刷新。

Makepad 和 Floem 仅在 X11 下启用托盘。检测到服务后，独立进程管理托盘。点击图标可隐藏或显示原窗口。通过标题栏关闭窗口后，再点击托盘会按已保存的进度和书签重新打开原书。若文件路径和内容均未改变，还会恢复侧栏标签、已提交的查找和当前匹配。查找词只经进程间的私有套接字传递，不写入阅读记录。未提交的输入和窗口尺寸不会随窗口重建而恢复。托盘服务消失时会恢复隐藏的窗口。

## 验证

```sh
cargo fmt --all --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked -p txtreader-iced --all-targets -- -D warnings
cargo +stable test --locked -p txtreader-gpui
```

默认测试覆盖共享核心和 egui。仓库的 Rust 工作流支持手动触发所有界面分组构建。按包单独构建可以检查各目标是否遗漏依赖。Tauri 和 Dioxus 需选择兼容同一 Wry 版本的依赖，更新锁文件后应分别验证两个目标。


### 阅读性能基准

从仓库根目录运行。测试使用临时书籍和独立的阅读记录。默认测试会跳过这些计时用例。

```sh
for mib in 10 100 500; do
    TXTREADER_BENCH_MIB=$mib cargo test --release --locked -p txtreader-core --lib desktop::tests::perf::large_book -- --ignored --exact --nocapture
done
for mib in 1 10 100; do
    TXTREADER_BENCH_MIB=$mib cargo test --release --locked -p txtreader-core --lib desktop::tests::perf::reading_session -- --ignored --exact --nocapture
done
cargo test --release --locked -p txtreader-core --lib desktop::tests::perf::highlighted_page -- --ignored --exact --nocapture
cargo test --release --locked -p txtreader --bin txtreader viewport::bench::scroll_and_redraw -- --ignored --exact --nocapture
```

- `large_book` 生成每章 16 KiB 的 UTF-8 小说。样书写入不计时，通常命中系统页缓存。对不超过 128 MiB 的文件，`open_us` 从提交打开请求计到首屏快照就绪，`locate_us` 从提交搜索计到显示书尾唯一命中。更大的文件只检查是否拒绝打开。
- 同一测试独立测量内存文本的自动分章、常见单字搜索和唯一短语搜索，分别输出 `parse_us`、`frequent_us` 和 `unique_us`。测试会核对每章偏移、命中数和书尾命中位置。500 MiB 仅用于验证文件限制和测试内存算法。
- `reading_session` 从提交打开请求计到共享核心完成后台任务并生成首屏快照，包含阅读记录写入。另测 2,000 次空闲刷新，以及提交高频单字后立即换词、定位到书尾唯一结果的耗时。测试规模上限为 128 MiB。
- `highlighted_page` 对同一张含搜索高亮的页面生成并克隆 5,000 次快照。比较时应核对正文长度与命中数。
- `scroll_and_redraw` 预热后测量 400 帧静止重绘、800 帧普通滚动和 800 帧搜索高亮滚动。`marks` 和 `visible` 分别统计提交和可见的高亮矩形。`show_us` 是视口绘制累计耗时，`total_us` 还包括 egui 界面处理和 CPU 三角化。`p95_ns` 和 `p99_ns` 为单帧耗时分位数。测试不含 GPU 显示和垂直同步。

比较两个版本时，在同一机器上使用相同的测试代码、工具链和输入，交替运行至少五组。先核对可见高亮数、位置校验和与终点，再比较中位数和取值范围。

### Linux 桌面性能对比

`tests/desktop_bench.py` 使用下节的桌面回归环境，另需 GTK 3、Pillow、psutil 和 XTEST。传入本地构建的可执行文件。可同时测量 Qt 和 Rust 版本。

```sh
python3 rust/tests/desktop_bench.py build/TXTReader target/release/txtreader \
    target/release/txtreader-fltk --rounds 5 --sizes 1 10 100 > samples.jsonl
python3 rust/tests/desktop_bench.py target/release/txtreader \
    --startup-only --rounds 10 --stdin null > startup.jsonl
```

用 `--startup-only` 单独测量欢迎页。脚本按 egui 默认亮色界面的工具栏位置检测深色文字和浅色背景。其他布局或深色主题需要先核对采样区域和明暗阈值。此模式不生成样书，输出 `mb=0`，不能与 `--sizes` 或 `--scroll-steps` 同用。

默认生成 1、10、100 MB 的 UTF-8 中文样书，每章 10,000 字节。每个样本独立启动进程，使用空白配置和独立的缓存目录。每轮反转程序顺序。脚本将同一文件从欢迎页拖入每个程序，核对窗口标题和正文像素，再按 `j` 检查正文变化。每次尝试输出一行 JSON，失败行带有 `error`，任何失败都会让命令以非零状态退出。

| 字段 | 含义 |
| --- | --- |
| `map_ms` | 从创建进程到主窗口映射的毫秒数。此时界面可能仍在绘制 |
| `welcome_ms` | 从创建进程到首次检测到欢迎页工具栏的毫秒数，包含约 4 毫秒间隔的轮询和截图耗时 |
| `welcome_mib` | 检测到工具栏 0.8 秒后，应用及其子进程的 RSS 之和，单位 MiB |
| `open_ms` | 从释放鼠标到标题为书名且正文可见的毫秒数 |
| `rss_mib` | 空闲时应用及其子进程的 RSS 之和，单位 MiB。共享页可能重复计数 |
| `post_open_pct` | 正文出现 3.3 秒后采样约 1 秒的进程树 CPU 占用率，包含滚动条淡出等短时开销。与旧版脚本的 `idle_pct` 对应 |
| `idle_pct` | 正文出现 6 秒后采样约 2 秒的进程树 CPU 占用率。两项 CPU 指标均以 100% 表示一颗逻辑核心 |
| `scroll_ms` | 从发送 `j` 到首次观察到正文像素变化的毫秒数，包含截图和约 4 毫秒轮询间隔 |

`--stdin` 默认继承当前标准输入。传入 `--stdin null` 可模拟标准输入指向 `/dev/null` 的后台启动，`--stdin pipe` 模拟没有数据的打开管道。用 `--scroll-steps 12` 交替按 `j` 和 `k` 共 12 次。每次正文变化后等 130 毫秒再发下一键。`scroll_ms` 仍记录第一次响应，多次滚动时 `scroll_samples_ms` 包含所有响应耗时。

按程序和文件大小分别统计成功次数、中位数与范围。样书刚写入磁盘，通常已在系统页缓存中。Xvfb 常使用软件渲染。测试数据适合定位异常，无法代表真实显卡的帧率。CPU 计数有时间粒度，读数为零只表示采样期间未检测到消耗。

Makepad 1.0 在 Linux X11 下连续绘制且没有新事件时，只等待 X11 连接，最长等待 8 毫秒，与框架的信号计时周期一致。标准输入指向 `/dev/null` 时不会因此持续唤醒。

### Linux 桌面回归

`tests/desktop.py` 需要 Xvfb、xdotool、dbus-run-session，以及安装了 Xlib、dbus 和 PyGObject 的 Python 3。每次使用独立的显示环境、会话总线和临时阅读记录。普通模式检查双键跳转被打断、组合键、跨空白段的书签位置、章节边界、切换全屏后防误删、主动聚焦后在全屏内外删除书签和无托盘时退出。`--title` 从窗口系统读取标题，检查多段文件名只去掉最后一个扩展名。`--welcome` 检查欢迎页标题和未打开书籍时设置并保存章节规则。`--rule` 在阅读中追加章节，验证改规则后能读入新内容，并检查留空提交时原规则保持不变。`--drop` 需要 GTK 3 的 PyGObject 绑定，用真实的文件拖放检查欢迎页打开、拒绝错误后缀、正文换书后的标题和再次拖入原书时使用的分章规则。`--revision` 会修改第一章的两个字，重开后检查第二章的进度和书签。对 Xilem 和 winit 还会检查按住 `M` 切回窗口时是否误触书签。托盘模式检查图标显隐、关闭后恢复、继续查找、原书书签操作、菜单退出以及托盘服务消失后的恢复。Linux 前端默认启用 `tray`，测试会模拟 StatusNotifierWatcher。

`--night`、`--visual`、`--trimmed`、`--dynamic`、`--fullscreen`、`--tray` 和 `--tray-loss` 还需要支持 XCB 的 Pillow、中文字体和 100% 显示缩放。`--night` 在独立会话总线上模拟系统配色变化，检查 XP、暗色和 Mac OS X 的实际纸色及夜间重启后的恢复。`--trimmed` 验证段首被裁掉的空白仍计入搜索结果，正文只高亮完整匹配。`--dynamic` 检查动态背景下的当前匹配、其他匹配和渐变后的高亮配色。`--fullscreen` 检查聚焦搜索框时正文是否保持原位、查找栏内切换全屏、全屏搜索高亮，以及提交空搜索或按 `Esc` 收起查找栏后是否恢复原画面。`--visual` 检查 XP 主题的章标题色、正文色、短段间距、自动滚动、暂停位置、窄窗搜索高亮和清空后重新查找。对 Iced 还会检查正文是否覆盖底栏。`--undo` 检查用 `M` 和列表的 `Delete` 删除书签后能否恢复，并验证输入框内撤销不会改动书签。可将下方命令中的可执行文件换成其他 Rust 前端。

```sh
cargo build --locked -p txtreader
python3 rust/tests/desktop.py target/debug/txtreader
python3 rust/tests/desktop.py target/debug/txtreader --undo
python3 rust/tests/desktop.py target/debug/txtreader --title
python3 rust/tests/desktop.py target/debug/txtreader --welcome
python3 rust/tests/desktop.py target/debug/txtreader --rule
python3 rust/tests/desktop.py target/debug/txtreader --revision
python3 rust/tests/desktop.py target/debug/txtreader --drop
python3 rust/tests/desktop.py target/debug/txtreader --fullscreen
python3 rust/tests/desktop.py target/debug/txtreader --visual
python3 rust/tests/desktop.py target/debug/txtreader --trimmed
python3 rust/tests/desktop.py target/debug/txtreader --night
python3 rust/tests/desktop.py target/debug/txtreader --dynamic
python3 rust/tests/desktop.py target/debug/txtreader --tray
python3 rust/tests/desktop.py target/debug/txtreader --tray-loss
```
