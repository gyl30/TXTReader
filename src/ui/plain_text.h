#ifndef TXTREADER_PLAIN_TEXT_H
#define TXTREADER_PLAIN_TEXT_H

#include <QString>
#include <QTextDocument>

// 书名和章节名来自外部文件，不能让 Qt 当成标记解释。

// 菜单把 & 当成快捷键标记。
inline QString plain_menu_text(QString text) { return text.replace('&', "&&"); }

// 悬停提示会自动识别富文本。
inline QString plain_tool_tip(const QString& text) { return Qt::mightBeRichText(text) ? Qt::convertFromPlainText(text) : text; }

#endif    // TXTREADER_PLAIN_TEXT_H
