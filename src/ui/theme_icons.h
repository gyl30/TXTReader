#ifndef TXTREADER_THEME_ICONS_H
#define TXTREADER_THEME_ICONS_H

#include <QIcon>

enum class theme_icon
{
    app,
    warning,
    clear,
};

// 当前主题风格的图标。切换主题后需要重新获取。
QIcon load_theme_icon(theme_icon icon);

QIcon load_toolbar_icon(const QString& name, const QString& checked_name, const QColor& color);

#endif    // TXTREADER_THEME_ICONS_H
