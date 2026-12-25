#ifndef TXTREADER_EXCERPT_H
#define TXTREADER_EXCERPT_H

#include <QString>

namespace txtreader
{
namespace parser
{

// 从 offset 起截取一小段单行文字，供列表显示。leading 是最多往前带上的字符数，不会跨行。
QString excerpt(const QString& text, qsizetype offset, qsizetype leading = 0);

}    // namespace parser
}    // namespace txtreader

#endif    // TXTREADER_EXCERPT_H
