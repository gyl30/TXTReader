#ifndef TXTREADER_APP_THEME_H
#define TXTREADER_APP_THEME_H

#include <QColor>
#include <QList>
#include <QPalette>
#include <QSize>
#include <QString>

// 自绘窗口边框。active 无效时从主题文字颜色推算。
struct window_frame_style
{
    QColor active;
    QColor inactive;
    int width = 1;
};

enum class window_button_style
{
    symbols,    // 右侧，始终显示符号
    lights,     // 左侧的圆形按钮，指针移到按钮组上才显示符号
};

struct title_bar_style
{
    int height = 36;
    QSize button_size = {46, 36};    // 默认占满标题栏高度并贴住右上角，最大化后指针甩到角上就能点到
    int button_spacing = 0;
    int button_margin = 0;    // 靠边的按钮到窗口边框的距离
    int glyph_width = 1;
    int glyph_size = 10;
    window_button_style buttons = window_button_style::symbols;
    bool show_icon = false;    // 主窗口标题左侧显示程序图标
};

// 整个程序的外观。阅读区域的底色见 reading_background。
struct app_theme
{
    QString id;    // 写入配置文件，不要改动
    QString name;
    QColor window;    // 窗口和对话框的底色
    QColor base;      // 输入框、列表和菜单的底色
    QColor text;
    QColor muted_text;
    QColor accent;
    QColor accent_text;
    QString default_background;        // 没选过背景时使用的 reading_background
    QString extra_style_sheet = {};    // 资源路径，内容追加在通用样式之后
    window_frame_style frame = {};
    title_bar_style title_bar = {};
    QString icon_set = "flat";    // 资源目录 themes/icons 下的子目录

    [[nodiscard]] QPalette palette() const;
    [[nodiscard]] QColor frame_color(bool active) const;
};

const QList<app_theme>& app_themes();

// 找不到时返回第一个主题。
const app_theme& find_app_theme(const QString& id);

#endif    // TXTREADER_APP_THEME_H
