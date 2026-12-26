fn main() {
    let builder = cxx_qt_build::CxxQtBuilder::new()
        .qt_module("Widgets")
        .qt_module("Gui")
        .qt_module("Svg")
        .include_prefix("reader")
        .crate_include_root(Some("src".into()))
        .file("src/main.rs")
        .qrc("../../../src/ui/themes/themes.qrc")
        .cpp_files([
            "../../../src/ui/app_theme.cpp",
            "../../../src/ui/current_theme.cpp",
            "../../../src/ui/dialogs.cpp",
            "../../../src/ui/theme_icons.cpp",
            "../../../src/ui/title_bar.h",
            "../../../src/ui/title_bar.cpp",
            "../../../src/ui/window_chrome.h",
            "../../../src/ui/window_chrome.cpp",
            "../../../src/ui/qt_text_translator.h",
            "../../../src/ui/qt_text_translator.cpp",
            "src/window.cpp",
        ]);
    println!("cargo:rerun-if-changed=../../../src/ui");
    println!("cargo:rerun-if-changed=../../../log.h");
    // SAFETY: 只追加项目头文件目录和资源别名。CXX-Qt 的 rcc 把 .qrc
    // 后缀保留为 _qrc，CMake 生成的同名资源则没有此后缀。
    unsafe {
        builder.cc_builder(|cc| {
            cc.include("../../../third/spdlog/include")
                .include("../../../src/ui")
                .define("qInitResources_themes", "qInitResources_themes_qrc");
        })
    }
    .build();
}
