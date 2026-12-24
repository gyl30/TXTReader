#ifndef TXTREADER_APPLICATION_THEME_H
#define TXTREADER_APPLICATION_THEME_H

#include "reading_theme.h"

// 主题作用于整个应用，包括所有对话框和菜单。
void apply_application_theme(const reading_theme& theme);

// 最近一次应用的主题，供自绘控件取色。
const reading_theme& application_theme();

#endif    // TXTREADER_APPLICATION_THEME_H
