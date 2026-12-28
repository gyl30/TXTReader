# TXTReader

[Windows Download](https://github.com/gyl30/TXTReader/releases/download/v1.0.0/TXTReader-mingw-x64-release.zip)


<img width="2560" height="1540" alt="image" src="https://github.com/user-attachments/assets/6edf0409-e91b-42eb-8ddf-1aa1dedcc814" />

## 构建与运行

两个版本都从仓库根目录构建。它们使用独立的可执行文件和阅读记录，可以同时安装。

### Rust 版

默认构建 egui 阅读器。需要 Rust 1.94 或更新的稳定版和中文字体，Linux 桌面还需 OpenGL、X11 或 Wayland。省略文件路径时，可从「最近」打开已有记录。

```sh
cargo build --release --locked
cargo run --release --locked -- "小说.txt"
```

仓库内有 15 个独立的 Rust 可执行目标。用 `-p` 指定要比较的界面，Cargo 只编译选中目标的依赖。例如分别构建 FLTK 和 GPUI，后者需要 Rust 1.100 或更新版本。

```sh
cargo build --release --locked -p txtreader-fltk
cargo +stable run --release --locked -p txtreader-gpui -- "小说.txt"
```

可执行文件位于 `target/release/`，名称与包名相同，Windows 下带 `.exe`。详见 [全部目标、系统依赖和功能差异](rust/README.md)。

- 读取不超过 128 MiB 的本地文本。默认 egui 界面支持拖放文件。若短文出现乱码，右键点击底栏章节名可手动指定编码。
- Rust 各界面会尝试修复窗口标题和最近阅读中的中文文件名乱码。打开文件和保存进度仍使用原路径，磁盘上的文件名不会改变。
- 章节规则在全文中匹配，可跨行，也可在一行内识别多个标题。优先使用 Rust `regex`，前后查找等语法使用限制回溯次数的 `fancy-regex`。留空保持原规则。修改规则后会重新读取文件，成功后更新目录。目录候选限 10 万项，全文搜索保留全部命中。
- 默认 egui 版通过「切换主题」或 `Ctrl+T` 在亮色、暗色、Windows XP 和 Mac OS X 之间循环。每套主题分别记住阅读纸色，各界面的标题栏和控件差异见[主题对照](rust/README.md#主题)。
- 所有 Rust 目标共用系统配置目录中的 `txtreader-rust/history.json`，Linux 默认为 `~/.config/txtreader-rust/history.json`。只有获得写锁的第一个实例保存记录。比较界面时，可退出当前版本再用另一版本打开同一本书，验证进度与书签。

### C++ 版

C++ 版与 Rust 版都读取不超过 128 MiB 的本地普通文件。空白文本及解码后包含空字符的输入会提示错误。

准备支持 C++17 的编译器、CMake、Qt 6（Widgets、Core、Svg 和 Test）、Boost.Locale 1.83 或更新版本、Iconv 和 uchardet。已有 CMake 构建不依赖 Rust。

```sh
cmake -S . -B build -DTXTREADER_BUILD_TESTS=ON
cmake --build build --config Release
ctest --test-dir build -C Release --output-on-failure
```

单配置构建的程序位于 `build/TXTReader`。使用 Visual Studio 多配置生成器时，程序位于 `build/Release/TXTReader.exe`。

### 阅读界面

Rust 版使用单行工具栏。默认 egui 版在窄窗口下将全部按钮切换为 SVG 图标。按 `M` 切换书签，按单引号打开书签列表。按 `/` 聚焦搜索框，回车查找，按 `Esc` 将焦点移回正文。全屏时按 `/` 临时查找，提交或按 `Esc` 后回到全屏阅读。CXX-Qt 版沿用 Qt 桥接层的工具栏和独立查找栏。

C++ 版使用单行工具栏，标题栏、边框和窗口按钮随主题切换。窗口放不下全部文字时，按钮会一起切换为图标，悬停可查看操作名称。打开文件后左侧直接显示目录，按单引号打开书签列表。按 `/` 聚焦右侧的搜索框，回车查找，按 `Esc` 回到正文。按 `F5` 开始或暂停自动滚动，随时可以点击「加速」「减速」。按 `Ctrl+T` 切换主题。默认亮色主题下，工具栏、目录和状态栏与正文共用纸色。

两版都可以按 `[[` 跳到上一章，按 `]]` 跳到下一章，也可以在目录中选择章节。按 `Ctrl+R` 编辑章节规则，按 `Ctrl+P` 切换全屏。搜索后用 `n` 和 `Shift+N` 前后跳转。

右键点击正文可为所在行添加或取消书签，也可以打开书签列表。按单引号打开书签列表，选中书签后可按 `Delete` 删除。全屏隐藏列表时不会删除书签。

清空最近阅读前会提示影响条数。确认后列表清空，当前书可以继续阅读，原文件、进度和书签都会保留。

## 模糊测试

`cargo test --locked` 和启用 `TXTREADER_BUILD_TESTS` 的 CTest 默认各跑 64 个种子，从 0 开始。两版独立生成合法的多语种文本，核对带 BOM 的 UTF-8、UTF-16 和 UTF-32 解码、换行、章节标题及位置。相同种子只在同一版本的同一测试中复现相同输入。

Rust 还会随机改变行宽、页高、分块大小和字距，核对以下行为。

- 逐行和整页往返后可回到原文位置。跨过空白段时保留段内空格。
- 窄行里的缩进不能单独占一行。选区和换行不能拆开组合字符或表情。
- 同一行有多个书签时，搜索、重启、调整窗口和回翻后仍能删除选中的书签。
- 暂停自动滚动后，无效导航和整页往返保留行内偏移。egui 还会核对分步滚动和半页往返后的首行位置。
- 搜索结果跨过每组 200 条的边界时，调整窗口后列表选中项与正文高亮仍指向同一处。
- 同一本书的部分副本丢失后，重启并打开剩余副本仍能恢复最新进度和书签。
- 每个种子另生成 32 步阅读操作，在临时目录中保存并重启一次，检查四套主题的纸色、动态背景、阅读进度和书签。

按上文构建 C++ 测试后，可在仓库根目录用以下命令扩大测试范围。只测一个版本时，执行对应的测试命令即可。

```sh
export TXTREADER_FUZZ_SEED=0
export TXTREADER_FUZZ_CASES=4096
cargo test --locked --release -p txtreader-core fuzz
cargo test --locked -p txtreader viewport::fuzz
ctest --test-dir build -C Release -R '^test_fuzz$' --no-tests=error --output-on-failure
unset TXTREADER_FUZZ_SEED TXTREADER_FUZZ_CASES
```

复现单个失败时，将 `TXTREADER_FUZZ_SEED` 设为日志中的种子，将 `TXTREADER_FUZZ_CASES` 设为 `1`。两项参数都接受十进制 32 位无符号整数。样本数必须大于零，种子递增到 4294967295 后回到 0。

## 快捷键

以下为 C++ 和默认 egui 版的快捷键。其他 Rust 界面的差异见 [界面对照表](rust/README.md)。

| 按键 | 功能 |
|---|---|
| `j` / `k` | 向下 / 向上一行 |
| `Ctrl+D` / `Ctrl+U` | 向下 / 向上半页 |
| `Ctrl+F` / `Ctrl+B` | 向下 / 向上一页 |
| `gg` / `G` | 全书开头 / 末尾 |
| `]]` / `[[` | 下一章 / 上一章 |
| `/` | 搜索，回车确认 |
| `n` / `N` | 下一个 / 上一个搜索结果 |
| `m` | 给屏幕顶部那一行添加书签，再按一次删除；也可以在正文上点右键 |
| `'` | 打开书签列表，`Delete` 删除选中的书签 |
| `Esc` | 离开搜索框，或退出全屏 |
| `Ctrl+P` | 切换全屏 |
| `Ctrl+T` | 切换主题 |
| `Ctrl+O` | 打开文件 |
| `Ctrl+R` | 设置章节规则 |
| `F5` | 开始 / 停止自动滚动 |
