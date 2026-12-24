#include "qt_text_translator.h"

#include <QHash>

QString qt_text_translator::translate(const char* context, const char* source_text, const char* disambiguation, int n) const
{
    Q_UNUSED(disambiguation);
    Q_UNUSED(n);
    static const QHash<QByteArray, QString> texts = {
        {"QFontDialog/&Font", "字体(&F)"},
        {"QFontDialog/Font st&yle", "字形(&Y)"},
        {"QFontDialog/&Size", "大小(&S)"},
        {"QFontDialog/Effects", "效果"},
        {"QFontDialog/Stri&keout", "删除线(&K)"},
        {"QFontDialog/&Underline", "下划线(&U)"},
        {"QFontDialog/Sample", "示例"},
        {"QFontDialog/Wr&iting System", "书写系统(&I)"},
        {"QFontDatabase/Any", "全部"},
        {"QPlatformTheme/OK", "确定"},
        {"QPlatformTheme/&OK", "确定"},
        {"QPlatformTheme/Cancel", "取消"},
        {"QPlatformTheme/&Cancel", "取消"},
        {"QWidgetTextControl/&Undo", "撤销(&U)"},
        {"QWidgetTextControl/&Redo", "重做(&R)"},
        {"QWidgetTextControl/Cu&t", "剪切(&T)"},
        {"QWidgetTextControl/&Copy", "复制(&C)"},
        {"QWidgetTextControl/&Paste", "粘贴(&P)"},
        {"QWidgetTextControl/Delete", "删除"},
        {"QWidgetTextControl/Select All", "全选"},
        {"QLineEdit/&Undo", "撤销(&U)"},
        {"QLineEdit/&Redo", "重做(&R)"},
        {"QLineEdit/Cu&t", "剪切(&T)"},
        {"QLineEdit/&Copy", "复制(&C)"},
        {"QLineEdit/&Paste", "粘贴(&P)"},
        {"QLineEdit/Delete", "删除"},
        {"QLineEdit/Select All", "全选"},
    };
    return texts.value(QByteArray(context) + '/' + source_text);
}
