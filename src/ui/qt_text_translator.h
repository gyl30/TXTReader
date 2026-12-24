#ifndef TXTREADER_QT_TEXT_TRANSLATOR_H
#define TXTREADER_QT_TEXT_TRANSLATOR_H

#include <QTranslator>

// 翻译界面上会出现的 Qt 内置文字，不依赖系统是否安装 Qt 语言包。
class qt_text_translator : public QTranslator
{
    Q_OBJECT

   public:
    using QTranslator::QTranslator;

    [[nodiscard]] QString translate(const char* context, const char* source_text, const char* disambiguation, int n) const override;
    [[nodiscard]] bool isEmpty() const override { return false; }
};

#endif    // TXTREADER_QT_TEXT_TRANSLATOR_H
