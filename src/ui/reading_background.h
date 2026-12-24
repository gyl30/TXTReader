#ifndef TXTREADER_READING_BACKGROUND_H
#define TXTREADER_READING_BACKGROUND_H

#include <QColor>
#include <QList>
#include <QString>

// 阅读区域的底色，以及在这个底色上清晰可读的文字颜色。与程序主题相互独立。
struct reading_background
{
    QString id;    // 写入配置文件，不要改动
    QString name;
    QColor color;
    QColor text;
    QColor heading;
    QColor highlight;
    QColor highlighted_text;
};

const QList<reading_background>& reading_backgrounds();

// 找不到时返回第一个背景。
const reading_background& find_reading_background(const QString& id);

#endif    // TXTREADER_READING_BACKGROUND_H
