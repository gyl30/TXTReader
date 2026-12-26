#include "dialogs.h"

#include <QFontDialog>
#include <QInputDialog>
#include <QMessageBox>
#include <QPushButton>

#include "theme_icons.h"
#include "window_chrome.h"

bool confirm_clear_recent(QWidget* parent, qsizetype count)
{
    QMessageBox dialog(QMessageBox::Question, "清空最近阅读",
                       QString("清空 %1 条最近阅读记录？原文件、阅读进度和书签会保留。").arg(count),
                       QMessageBox::Ok | QMessageBox::Cancel, parent);
    dialog.button(QMessageBox::Ok)->setText("清空记录");
    dialog.button(QMessageBox::Cancel)->setText("取消");
    dialog.setDefaultButton(QMessageBox::Cancel);
    window_chrome::install(&dialog);
    return dialog.exec() == QMessageBox::Ok;
}

void show_warning(QWidget* parent, const QString& title, const QString& text)
{
    QMessageBox dialog(QMessageBox::Warning, title, text, QMessageBox::Ok, parent);
    dialog.setIconPixmap(load_theme_icon(theme_icon::warning).pixmap(32));
    dialog.setTextFormat(Qt::PlainText);
    dialog.button(QMessageBox::Ok)->setText("确定");
    window_chrome::install(&dialog);
    dialog.exec();
}

std::optional<QString> prompt_text(QWidget* parent, const QString& title, const QString& label, const QString& initial)
{
    QInputDialog dialog(parent);
    dialog.setWindowTitle(title);
    dialog.setLabelText(label);
    dialog.setTextValue(initial);
    dialog.setOkButtonText("确定");
    dialog.setCancelButtonText("取消");
    dialog.resize(480, dialog.sizeHint().height());
    window_chrome::install(&dialog);
    if (dialog.exec() != QDialog::Accepted)
    {
        return std::nullopt;
    }
    return dialog.textValue();
}

std::optional<QFont> choose_font(QWidget* parent, const QString& title, const QFont& initial)
{
    QFontDialog dialog(initial, parent);
    dialog.setOption(QFontDialog::DontUseNativeDialog);    // 系统字体对话框不跟随主题
    dialog.setWindowTitle(title);
    window_chrome::install(&dialog);
    if (dialog.exec() != QDialog::Accepted)
    {
        return std::nullopt;
    }
    return dialog.selectedFont();
}
