#ifndef TXTREADER_CURRENT_THEME_H
#define TXTREADER_CURRENT_THEME_H

#include "app_theme.h"

// 主题作用于整个应用，包括所有对话框和菜单。
void set_current_theme(const app_theme& theme);

// 经典阅读布局和其他主题共用标题栏样式与工具栏布局。
QString window_bars_style_sheet(const app_theme& theme);

// 最近一次应用的主题，供自绘控件取色。
const app_theme& current_theme();

#endif    // TXTREADER_CURRENT_THEME_H
