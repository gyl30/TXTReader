#ifndef TXTREADER_READING_THEME_H
#define TXTREADER_READING_THEME_H

#include <QColor>
#include <QList>
#include <QPalette>
#include <QString>

struct reading_theme
{
    QString id;    // 写入配置文件，不要改动
    QString name;
    QColor background;
    QColor text;
    QColor muted_text;
    QColor accent;
    QColor accent_text;

    [[nodiscard]] QPalette palette() const;
};

const QList<reading_theme>& reading_themes();

// 找不到时返回第一个主题。
const reading_theme& find_reading_theme(const QString& id);

#endif    // TXTREADER_READING_THEME_H
