#ifndef TXTREADER_READING_STYLE_H
#define TXTREADER_READING_STYLE_H

#include <QFont>

struct reading_style
{
    QFont font;
    qreal line_spacing = 1.5;
    qreal letter_spacing = 1.5;
    int max_chars_per_line = 0;    // 默认使用整个阅读区，设置正数时按汉字宽度限宽并居中
};

#endif    // TXTREADER_READING_STYLE_H
