# Rust Slint 阅读器

仓库根目录的 Cargo 工作区包含 [Slint 阅读器](ui/slint/src/main.rs) 和 [阅读核心](core/src/lib.rs)。Slint 是唯一的 Rust 可执行目标，使用 winit 创建窗口，使用软件渲染器绘制界面。C++ 版仍通过 CMake 独立构建。

## 构建与运行

需要 Rust 1.94 或更新的稳定版和中文字体。Linux 需要 X11 或 Wayland 桌面，Ubuntu 可安装 `libfontconfig1-dev` 和 `libxkbcommon-dev`。文件选择使用 `rfd`，Linux 桌面需提供 XDG Desktop Portal。

在仓库根目录运行以下命令。

```sh
cargo build --release --locked
cargo run --release --locked -- "小说.txt"
```

可执行文件是 `target/release/txtreader-slint`，Windows 下带 `.exe`。省略文件路径会显示欢迎页。支持拖入扩展名为 `.txt` 的文件，忽略大小写。通过命令行或文件对话框打开时不限制扩展名。文件大小上限为 128 MiB。

阅读记录和偏好仍保存在系统配置目录的 `txtreader-rust/history.json`。旧版 Rust 记录可继续使用。只有获取写锁的实例会保存更改。

## 主题

启动和运行时通过 `mundy` 读取系统配色偏好。只有「暗色」属于夜间主题，「亮色」、Windows XP 和 Mac OS X 都属于日间主题。系统开启夜间模式时保存当前日间主题，切回日间后恢复它。夜间关闭阅读器，再次启动时也能恢复。手动切换立即生效，直到系统配色再次变化或重启阅读器。

Linux 通过 XDG Desktop Portal 的 `org.freedesktop.appearance` 获取配色偏好。系统从暗色切回默认时，也会恢复之前的日间主题。

点击「切换主题」或按 `Ctrl+T` 按下表顺序循环。每套主题分别记住上次选择的纸色。开启动态背景后，浅色纸采用米黄的文字和查找配色，深色纸采用炭黑的配色。其他匹配项的底色随纸色渐变。关闭后恢复原纸色，同一窗口再次开启时从上次渐变所在的色段开始。

| 主题 | 配置标识 | 默认纸色 | 强调色 |
|---|---|---|---|
| 亮色 | `light` | 米黄 | `#7A5230` |
| 暗色 | `dark` | 炭黑 | `#D9A86C` |
| Windows XP | `xp` | 米白 | `#316AC5` |
| Mac OS X | `macos` | 云白 | `#2F6CC0` |

XP 主题使用蓝色渐变标题栏，Mac OS X 将三色窗口按钮放在左侧。旧版 Rust 配置中的暖色和亮色会迁移到亮色，夜间模式迁移到暗色，原纸色保留在迁移后的主题中。

主题定义位于 [core/src/theme.rs](core/src/theme.rs)，测试会比对 C++ 的主题名称、主色和默认纸色。修改 Qt 应用图标后，可用 `sh rust/core/src/theme/icons/render.sh` 更新 32×32 RGBA 图标。该维护脚本使用 rsvg-convert 和 ImageMagick，正常 Cargo 构建直接读取已生成的图标。

## 界面操作

排版会跳过空白段，去掉段落首尾的空格。搜索、书签和阅读记录仍使用原文位置。

新配置按 96 DPI 将 C++ 的 38 磅换算为约 51 个逻辑像素，默认行距 1.5 倍。阅读区默认使用可用宽度，保留历史配置中手动设置的行宽。正文优先使用细体，章节标题采用常规字重。字体缺少对应字重时由后端回退。标题和正文首行都缩进两个汉字，段落换行后的续行不重复缩进。

[工具栏](core/src/toolbar.rs) 定义了 18 个操作。默认窗口宽度 1024，目标最小尺寸 720 × 430。搜索框放在「切换主题」和「上一个」之间。宽度不足时整排切换成 SVG 图标，拉宽后恢复文字。「动态背景」开启时高亮，此时不能手动切换背景。点击「设置字体」后可输入字体名称或恢复默认字体。

按 `[[` 和 `]]` 切换章节，按 `M` 切换当前行的书签，按 `'` 打开书签列表，按 `Ctrl+R` 编辑章节规则，按 `Ctrl+P` 切换全屏。普通目录隐藏标签，查看书签或搜索结果时显示。

删除书签后，5 秒内按 `Ctrl+Z`（macOS 上按 `⌘Z`）可恢复最近删除的一条书签，正文停在原处。下一次增删书签、重新打开文件或换书后，上一次撤销机会失效。编辑文字时，这个快捷键留给输入框。

全屏保留侧栏的开关状态，隐藏工具栏和状态栏。按 `/` 临时展开工具栏并聚焦查找框，按回车提交或按 `Esc` 收起后仍处于全屏。再次按 `Esc` 退出全屏。在查找栏输入时仍可按 `Ctrl+P` 切换全屏。切换全屏会把焦点移回正文。清空查找内容会立即移除高亮，可直接输入新关键词。要删除书签，请先按单引号重新聚焦书签列表，再按 `Delete`。

- 自动滚动默认每 60 毫秒移动 1 像素。每次调速改变 1 毫秒，最快每 3 毫秒移动 1 像素。已有配置保留原速度。手动滚动、翻页或跳转到匹配结果时会暂停自动滚动。调速不会自动开始或暂停滚动。
- 目录、书签和搜索结果每组最多 200 项。超过一组时显示分组导航，首尾不可用的方向会禁用。手动切到其他目录组后，翻正文会保留正在浏览的组。切回当前章所在组或重新打开目录可恢复跟随。
- 双键跳转 `gg`、`[[` 和 `]]` 等待下一次按键。按错第二键会取消跳转，该键不会再触发阅读操作。例如依次按 `g`、`m` 不会添加书签。
- 点击「最近」弹出文件列表，按 `Esc` 取消，保持原来的侧栏和正文宽度。拖动目录与正文之间的分隔条调整宽度，侧栏和正文各保留至少 160 个逻辑像素，侧栏可以超过窗口宽度的一半。停止拖动 500 毫秒后保存。
- 清空最近阅读会显示实际影响条数。需要再次点击「确认清空」，可用 `Esc` 取消。右键书签操作使用点击行，`M` 使用阅读区顶行。
- 书签分两行显示章名和摘录。悬停可查看进度，右键可直接删除该行，正文位置不变。搜索结果的提示包含章名。
- 正文和列表分别记录内容版本，翻页不会重建未变的列表，动态纸色变化也无需重新计算分页。

## 阅读核心

快捷键见[主说明](../README.md#快捷键)。`Desktop` 按窗口大小预取文本，Slint 回报首个未完整显示的行在当前页面中的 UTF-8 偏移。核心将它换算为原文位置，用于向下翻页。向上翻页优先恢复实际看过的页首。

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
- 书籍、书签和进度以规范化正文的 UTF-8 字节偏移存储。Rust 版与 Qt 版的阅读记录相互独立。

## 系统托盘

默认启用 `tray`，在 Linux X11 上通过 `ksni` 连接系统托盘。检测到托盘服务时，关闭窗口会隐藏程序，点击图标恢复，使用托盘菜单中的「退出」结束程序。未检测到服务或处于 Wayland 会话时正常关闭。可运行 `cargo build --release --locked --no-default-features` 省去托盘依赖。

## 验证

```sh
cargo fmt --all --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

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
```

- `large_book` 生成每章 16 KiB 的 UTF-8 小说。样书写入不计时，通常命中系统页缓存。对不超过 128 MiB 的文件，`open_us` 从提交打开请求计到首屏快照就绪，`locate_us` 从提交搜索计到显示书尾唯一命中。更大的文件只检查是否拒绝打开。
- 同一测试独立测量内存文本的自动分章、常见单字搜索和唯一短语搜索，分别输出 `parse_us`、`frequent_us` 和 `unique_us`。测试会核对每章偏移、命中数和书尾命中位置。500 MiB 仅用于验证文件限制和测试内存算法。
- `reading_session` 从提交打开请求计到共享核心完成后台任务并生成首屏快照，包含阅读记录写入。另测 2,000 次空闲刷新，以及提交高频单字后立即换词、定位到书尾唯一结果的耗时。测试规模上限为 128 MiB。
- `highlighted_page` 对同一张含搜索高亮的页面生成并克隆 5,000 次快照。比较时应核对正文长度与命中数。

比较两个版本时，在同一机器上使用相同的测试代码、工具链和输入，交替运行至少五组。先核对可见高亮数、位置校验和与终点，再比较中位数和取值范围。

### Linux 桌面性能对比

`tests/desktop_bench.py` 使用下节的桌面回归环境，另需 GTK 3、Pillow、psutil 和 XTEST。传入本地构建的可执行文件。可同时测量 Qt 和 Rust 版本。

```sh
python3 rust/tests/desktop_bench.py build/TXTReader target/release/txtreader-slint --rounds 5 --sizes 1 10 100 > samples.jsonl
python3 rust/tests/desktop_bench.py build/TXTReader target/release/txtreader-slint --open-only --sizes 100 128 --crlf
python3 rust/tests/desktop_bench.py build/TXTReader target/release/txtreader-slint --chinese --open-only --sizes 1 10 50 100 128
python3 rust/tests/desktop_bench.py build/TXTReader target/release/txtreader-slint --sizes 100 --search-last 说道
python3 rust/tests/desktop_bench.py build/TXTReader target/release/txtreader-slint --sizes 128 --reload
python3 rust/tests/desktop_bench.py build/TXTReader target/release/txtreader-slint --stdin pipe --sizes 100 --rounds 5 --round-trip line
python3 rust/tests/desktop_bench.py build/TXTReader target/release/txtreader-slint --sizes 100 --highlight --auto-scroll-seconds 4 --ms-per-pixel 10
python3 rust/tests/desktop_bench.py target/release/txtreader-slint --sizes 100 --chinese --auto-scroll-seconds 1800 --rounds 1
python3 rust/tests/desktop_bench.py build/TXTReader target/release/txtreader-slint --sizes 100 --chinese --auto-scroll-seconds 15 --scale 1.5
python3 rust/tests/desktop_bench.py target/release/txtreader-slint \
    --startup-only --rounds 10 --stdin null > startup.jsonl
```

用 `--startup-only` 单独测量欢迎页。脚本按默认亮色界面的工具栏位置检测深色文字和浅色背景。其他布局或深色主题需要先核对采样区域和明暗阈值。此模式不生成样书，输出 `mb=0`，不能与 `--sizes` 或 `--scroll-steps` 同用。

默认生成 1、10、100 MB 的 UTF-8 中文样书，每章 10,000 字节。每个样本独立启动进程，使用空白配置和独立的缓存目录。每轮反转程序顺序。脚本将同一文件从欢迎页拖入每个程序，核对窗口标题和正文像素，再按 `j` 检查正文变化。每次尝试输出一行 JSON，失败行带有 `error`，任何失败都会让命令以非零状态退出。

`--chinese` 生成含人物、对白和空行的合成小说，每章复用相同的段落。可加 `--bom` 和 `--crlf` 测量带 UTF-8 签名和 Windows 换行的文件。用 `--search-last` 或 `--search-memory` 指定「的」「说道」「李清风」「哈哈」或「渡口的最后一盏灯还亮着」时自动使用这份样书。中文查询通过测试桌面的剪贴板粘贴。`last_highlight_ms` 从按回车计时，首项高亮后立即按 `Shift+N`，等到末项高亮才停止。

`--search-repeat` 在中文样书中搜索「说道」。首项高亮半秒后重新聚焦搜索框，保留原词。`repeat_ms` 记录再次按回车到下一处高亮的耗时。

`--reload` 先搜索中文样书中的长句，再把同一文件拖入原窗口。脚本检查主进程读取的字节数至少增加一个文件的大小、旧高亮消失且正文可见。峰值包含首次开书和搜索，可与重载前后的常驻内存一起看。

`--round-trip line` 在中文样书中按 12 次 `J` 再按 12 次 `K`，换成 `--round-trip half` 则各按 5 次 `Ctrl+D` 和 `Ctrl+U`。`scroll_samples_ms` 记录每次按键到检测到正文变化的毫秒数。`shifts_px` 记录正文移过的物理像素数，正值表示向书尾滚动，画面重叠不足以判断时记为 `null`。比较半页位移时以各自的正文视口高度为准。`restored_steps` 统计回翻后正文采样区与去程对应画面逐像素相同的次数。

`--highlight` 与 `--auto-scroll-seconds` 一起使用。脚本先确认「的」已高亮，再按 F5，测量自动滚动期间的画面变化次数、帧间隔和进程树 CPU 占用。结束时检查暂停后正文保持静止。

自动滚动还会比较相邻画面的正文像素行。至少 8 条不同的像素行给出相同位移才计入 `tracked_frames`。`scroll_px` 是这些帧的累计位移，`max_step_px` 是最大单帧位移，单位为物理像素。两者在没有可追踪帧时均为 `null`。只在 `tracked_frames` 等于 `frame_changes` 时用累计位移核对速度。100% 缩放、每像素 10 毫秒时，4 秒应移动约 400 像素。

`--scale` 设置自动滚动测试的界面缩放倍数，可选 1、1.25、1.5、1.75 或 2。分数缩放时，字形边缘的颜色可能随位置变化。可用 `grouped_scroll_px` 核对位移，125% 和 175% 时每 4 帧比较一次，150% 时每 2 帧比较一次。末尾不足一组的帧不计入。没有完整组或任一组无法匹配时返回 `null`。

`stable_frames` 统计能确定正向位移且移除新露出区域后，重叠正文逐像素相同的帧数。适合在同一渲染器和缩放倍数下对比。动态背景或抗锯齿变化也会降低这个计数。

`auto_rss_mib` 记录自动滚动开始时及此后每分钟的进程树常驻内存，单位为 MiB。连续滚动 30 分钟会得到 31 个样本。`auto_rss_delta_mib` 是停止采样时与开始时的差值。

可用 `--sizes 128` 测试 128 MB（128,000,000 字节）。`--crlf` 将样书换行改为 CRLF，减少章末填充以保持文件大小不变。`--open-only` 在正文出现半秒后采样并退出，不能同时测量滚动或搜索。

| 字段 | 含义 |
| --- | --- |
| `map_ms` | 从创建进程到主窗口映射的毫秒数。此时界面可能仍在绘制 |
| `welcome_ms` | 从创建进程到首次检测到欢迎页工具栏的毫秒数，包含约 4 毫秒间隔的轮询和截图耗时 |
| `welcome_mib` | 检测到工具栏 0.8 秒后，应用及其子进程的 RSS 之和，单位 MiB |
| `open_ms` | 从释放鼠标到标题为书名且正文可见的毫秒数 |
| `open_rss_mib` | `--open-only` 下记录开书后主进程的 RSS，单位 MiB |
| `peak_rss_mib` | `--open-only` 或 `--reload` 下记录主进程自启动以来的峰值 RSS（Linux `VmHWM`），单位 MiB |
| `reload_ms` | 从第二次释放鼠标到通过重载检查的毫秒数 |
| `before_reload_mib`、`reload_rss_mib` | 重载前和重载完成半秒后主进程的 RSS，单位 MiB |
| `rss_mib` | 空闲时应用及其子进程的 RSS 之和，单位 MiB。共享页可能重复计数 |
| `post_open_pct` | 正文出现 3.3 秒后采样约 1 秒的进程树 CPU 占用率，包含滚动条淡出等短时开销。与旧版脚本的 `idle_pct` 对应 |
| `idle_pct` | 正文出现 6 秒后采样约 2 秒的进程树 CPU 占用率。两项 CPU 指标均以 100% 表示一颗逻辑核心 |
| `scroll_ms` | 从发送 `j` 到正文中央窄条像素变化的毫秒数。轮询间隔为 0.5 毫秒，另用大图核对正文，核对耗时不计入结果 |
| `tail_ms`、`common_ms` | 启用 `--search` 时，从按下回车到正文首次高亮的毫秒数，包含截图和约 4 毫秒轮询间隔 |

`--search` 在滚动后依次搜索仅出现在末章末尾的 `moon` 和每章都出现的 `00`。脚本检查默认亮色主题的正文高亮色，耗时不包含输入关键词的时间，也不等待总数统计完成。此选项不能与 `--startup-only` 同用。

`--stdin` 默认继承当前标准输入。传入 `--stdin null` 可模拟标准输入指向 `/dev/null` 的后台启动，`--stdin pipe` 模拟没有数据的打开管道。用 `--scroll-steps 12` 交替按 `j` 和 `k` 共 12 次。每次正文变化后等 130 毫秒再发下一键。`scroll_ms` 仍记录第一次响应，多次滚动时 `scroll_samples_ms` 包含所有响应耗时。

按程序和文件大小分别统计成功次数、中位数与范围。样书刚写入磁盘，通常已在系统页缓存中。Xvfb 常使用软件渲染。测试数据适合定位异常，无法代表真实显卡的帧率。CPU 计数有时间粒度，读数为零只表示采样期间未检测到消耗。

### Linux 桌面回归

`tests/desktop.py` 需要 Xvfb、xdotool、dbus-run-session，以及安装了 Xlib、dbus 和 PyGObject 的 Python 3。每次使用独立的显示环境、会话总线和临时阅读记录。普通模式检查双键跳转被打断、组合键、跨空白段的书签位置、章节边界、切换全屏后防误删、主动聚焦后在全屏内外删除书签和无托盘时退出。`--title` 从窗口系统读取标题，检查多段文件名只去掉最后一个扩展名。`--welcome` 检查欢迎页标题和未打开书籍时设置并保存章节规则。`--rule` 在阅读中追加章节，验证改规则后能读入新内容，并检查留空提交时原规则保持不变。`--drop` 需要 GTK 3 的 PyGObject 绑定，用真实的文件拖放检查欢迎页打开、拒绝错误后缀、正文换书后的标题和再次拖入原书时使用的分章规则。`--revision` 会修改第一章的两个字，重开后检查第二章的进度和书签。托盘模式检查图标显隐、关闭后恢复、继续查找、原书书签操作、菜单退出以及托盘服务消失后的恢复。Linux 前端默认启用 `tray`，测试会模拟 StatusNotifierWatcher。

`--night`、`--visual`、`--trimmed`、`--dynamic`、`--fullscreen`、`--tray` 和 `--tray-loss` 还需要支持 XCB 的 Pillow、中文字体和 100% 显示缩放。`--night` 在独立会话总线上模拟系统配色变化，检查 XP、暗色和 Mac OS X 的实际纸色及夜间重启后的恢复。`--trimmed` 验证段首被裁掉的空白仍计入搜索结果，正文只高亮完整匹配。`--dynamic` 检查动态背景下的当前匹配、其他匹配和渐变后的高亮配色。`--fullscreen` 检查聚焦搜索框时正文是否保持原位、查找栏内切换全屏、全屏搜索高亮，以及提交空搜索或按 `Esc` 收起查找栏后是否恢复原画面。`--visual` 检查 XP 主题的章标题色、正文色、短段间距、自动滚动、暂停位置、窄窗搜索高亮和清空后重新查找。`--undo` 检查用 `M` 和列表的 `Delete` 删除书签后能否恢复，并验证输入框内撤销不会改动书签。

```sh
cargo build --locked
python3 rust/tests/desktop.py target/debug/txtreader-slint
python3 rust/tests/desktop.py target/debug/txtreader-slint --undo
python3 rust/tests/desktop.py target/debug/txtreader-slint --title
python3 rust/tests/desktop.py target/debug/txtreader-slint --welcome
python3 rust/tests/desktop.py target/debug/txtreader-slint --rule
python3 rust/tests/desktop.py target/debug/txtreader-slint --revision
python3 rust/tests/desktop.py target/debug/txtreader-slint --drop
python3 rust/tests/desktop.py target/debug/txtreader-slint --fullscreen
python3 rust/tests/desktop.py target/debug/txtreader-slint --visual
python3 rust/tests/desktop.py target/debug/txtreader-slint --trimmed
python3 rust/tests/desktop.py target/debug/txtreader-slint --night
python3 rust/tests/desktop.py target/debug/txtreader-slint --dynamic
python3 rust/tests/desktop.py target/debug/txtreader-slint --tray
python3 rust/tests/desktop.py target/debug/txtreader-slint --tray-loss
```
