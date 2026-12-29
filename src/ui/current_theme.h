#ifndef TXTREADER_CURRENT_THEME_H
#define TXTREADER_CURRENT_THEME_H

#include "app_theme.h"

// 主题样式表由谁承载。
enum class theme_style_scope
{
    application,    // 应用样式表，包括所有对话框和菜单
    window,         // 窗口自行设置样式表，应用样式表保持为空
};

// 主题的调色板始终作用于整个应用，样式表按 scope 设置。
void set_current_theme(const app_theme& theme, theme_style_scope scope);

// 经典阅读布局和其他主题共用标题栏样式与工具栏布局。
QString window_bars_style_sheet(const app_theme& theme);

// 最近一次应用的主题，供自绘控件取色。
const app_theme& current_theme();

#endif    // TXTREADER_CURRENT_THEME_H
