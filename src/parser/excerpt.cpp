#include "excerpt.h"

#include <algorithm>

namespace txtreader
{
namespace parser
{

static constexpr qsizetype kExcerptLength = 60;

QString excerpt(const QString& text, qsizetype offset, qsizetype leading)
{
    const qsizetype position = std::clamp<qsizetype>(offset, 0, text.size());
    qsizetype start = position;
    while (start > 0 && position - start < leading && text[start - 1] != '\n')
    {
        --start;
    }
    QStringView rest = QStringView(text).mid(start, kExcerptLength);
    // 表情和生僻字占两个 QChar，两端都不能只留半个
    if (!rest.isEmpty() && rest.front().isLowSurrogate())
    {
        rest = rest.mid(1);
    }
    if (!rest.isEmpty() && rest.back().isHighSurrogate())
    {
        rest.chop(1);
    }
    const qsizetype newline = rest.indexOf(QChar('\n'));
    return rest.left(newline == -1 ? rest.size() : newline).trimmed().toString();
}

}    // namespace parser
}    // namespace txtreader
