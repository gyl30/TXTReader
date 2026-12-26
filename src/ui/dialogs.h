#ifndef TXTREADER_DIALOGS_H
#define TXTREADER_DIALOGS_H

#include <optional>

#include <QFont>
#include <QString>

class QWidget;

// 与主窗口使用同一套标题栏和主题的对话框。取消时返回空。
bool confirm_clear_recent(QWidget* parent, qsizetype count);
void show_warning(QWidget* parent, const QString& title, const QString& text);
std::optional<QString> prompt_text(QWidget* parent, const QString& title, const QString& label, const QString& initial);
std::optional<QFont> choose_font(QWidget* parent, const QString& title, const QFont& initial);

#endif    // TXTREADER_DIALOGS_H
