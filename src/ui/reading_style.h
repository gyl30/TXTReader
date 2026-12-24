#ifndef TXTREADER_READING_STYLE_H
#define TXTREADER_READING_STYLE_H

#include <QFont>

struct reading_style
{
    QFont font;
    qreal line_spacing = 1.5;
    qreal letter_spacing = 1.5;
    int max_chars_per_line = 40;    // 以汉字宽度计，窗口更宽时正文居中
};

#endif    // TXTREADER_READING_STYLE_H
