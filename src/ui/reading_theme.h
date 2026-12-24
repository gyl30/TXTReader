#ifndef TXTREADER_READING_THEME_H
#define TXTREADER_READING_THEME_H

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

struct title_bar_style
{
    int height = 36;
    QSize button_size = {46, 36};    // 默认占满标题栏高度并贴住右上角，最大化后指针甩到角上就能点到
    int button_spacing = 0;
    int button_margin = 0;    // 最右侧按钮到窗口边框的距离
    int glyph_width = 1;
};

struct reading_theme
{
    QString id;    // 写入配置文件，不要改动
    QString name;
    QColor background;
    QColor text;
    QColor muted_text;
    QColor accent;
    QColor accent_text;
    QColor window = background;        // 对话框等窗口的底色
    QString extra_style_sheet = {};    // 资源路径，内容追加在通用样式之后
    window_frame_style frame = {};
    title_bar_style title_bar = {};
    QColor heading_text = text;    // 正文里的章节标题

    [[nodiscard]] QPalette palette() const;
    [[nodiscard]] QColor frame_color(bool active) const;
};

const QList<reading_theme>& reading_themes();

// 找不到时返回第一个主题。
const reading_theme& find_reading_theme(const QString& id);

#endif    // TXTREADER_READING_THEME_H
