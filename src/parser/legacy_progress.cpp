#include "legacy_progress.h"

#include <algorithm>

#include <QList>
#include <QRegularExpression>

namespace txtreader
{
namespace parser
{

static constexpr qsizetype kLegacyDuplicateByteDistance = 100;

QString legacy_default_chapter_regex() { return QStringLiteral("第[一二三四五六七八九十百千万两0-9]+章[^\\r\\n]*"); }

static QString legacy_title_head(const QString& title)
{
    static const QRegularExpression number(QStringLiteral("^第[0-9一二三四五六七八九十百千万两]+章"));
    static const QRegularExpression spaces(QStringLiteral("\\s"));
    const auto match = number.match(title);
    return match.hasMatch() ? match.captured(0) : QString(title).remove(spaces);
}

static qsizetype encoded_size(QStringView text, const std::string& encoding)
{
    if (encoding == "UTF-8")
    {
        return text.toUtf8().size();
    }
    return std::count_if(text.begin(), text.end(), [](QChar c) { return c.unicode() < 0x80; }) +
           (2 * std::count_if(text.begin(), text.end(), [](QChar c) { return c.unicode() >= 0x80; }));
}

qsizetype legacy_progress_offset(const QString& text, const std::string& encoding, const LegacyProgress& progress)
{
    // 旧版本用 boost::regex，其中 "." 可以匹配换行。
    const QRegularExpression pattern(progress.regex, QRegularExpression::MultilineOption | QRegularExpression::DotMatchesEverythingOption);

    QList<qsizetype> offsets;
    QString last_head;
    if (pattern.isValid())
    {
        auto it = pattern.globalMatch(text);
        while (it.hasNext())
        {
            const auto match = it.next();
            const qsizetype offset = match.capturedStart(0);
            const QString head = legacy_title_head(match.captured(0));
            if (!offsets.isEmpty() && head == last_head && offset - offsets.last() < kLegacyDuplicateByteDistance &&
                encoded_size(QStringView(text).mid(offsets.last(), offset - offsets.last()), encoding) < kLegacyDuplicateByteDistance)
            {
                continue;
            }
            offsets.append(offset);
            last_head = head;
        }
    }
    if (offsets.isEmpty())
    {
        offsets.append(0);
    }

    if (progress.chapter_index < 0 || progress.chapter_index >= offsets.size())
    {
        return 0;
    }
    const qsizetype start = offsets[progress.chapter_index];
    const qsizetype end = progress.chapter_index + 1 < offsets.size() ? offsets[progress.chapter_index + 1] : text.size();
    return start + static_cast<qsizetype>(static_cast<double>(end - start) * std::clamp(progress.ratio, 0.0, 1.0));
}

}    // namespace parser
}    // namespace txtreader
