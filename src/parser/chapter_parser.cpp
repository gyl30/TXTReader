#include "chapter_parser.h"

#include <algorithm>

#include <QRegularExpression>

#include "../../log.h"

namespace txtreader
{
namespace parser
{

// 目录和正文里常把同一个标题连写两遍，间隔小于该字符数时只保留第一个。
static constexpr qsizetype kDuplicateTitleDistance = 50;

static QString chapter_number_pattern() { return QStringLiteral("第[0-9０-９零〇一二两三四五六七八九十百千万]+章"); }

QString default_chapter_regex()
{
    // 章节号要在行首，或跟在"第一卷 "、"【书名】"这类前缀之后，避免把正文里提到的章节当成标题。
    return QStringLiteral("^(?:[^\\r\\n]{0,30}[ \\t　卷部集篇】》\\])）:：·.、])?") + chapter_number_pattern() + QStringLiteral("[^\\r\\n]*");
}

static QRegularExpression compile(const QString& regex) { return QRegularExpression(regex, QRegularExpression::MultilineOption); }

QString chapter_regex_error(const QString& regex)
{
    if (regex.isEmpty())
    {
        return QStringLiteral("正则表达式为空");
    }
    const QRegularExpression compiled = compile(regex);
    return compiled.isValid() ? QString() : compiled.errorString();
}

static QString title_head(const QString& title)
{
    static const QRegularExpression number(chapter_number_pattern());
    const auto match = number.match(title);
    return match.hasMatch() ? match.captured(0) : title.simplified();
}

static bool repeats_previous(const QList<ChapterInfo>& chapters, const ChapterInfo& chapter)
{
    return !chapters.isEmpty() && chapter.offset - chapters.last().offset < kDuplicateTitleDistance &&
           title_head(chapter.title) == title_head(chapters.last().title);
}

QList<ChapterInfo> parse_chapters(const QString& text, const QString& regex)
{
    QList<ChapterInfo> chapters;
    if (text.isEmpty())
    {
        return chapters;
    }

    const QRegularExpression pattern = compile(regex);
    if (pattern.isValid())
    {
        auto it = pattern.globalMatch(text);
        while (it.hasNext())
        {
            const auto match = it.next();
            const ChapterInfo chapter{match.captured(0).trimmed(), match.capturedStart(0)};
            if (!chapter.title.isEmpty() && !repeats_previous(chapters, chapter))
            {
                chapters.append(chapter);
            }
        }
    }
    else
    {
        LOG_ERROR("invalid chapter regex {}: {}", regex.toStdString(), pattern.errorString().toStdString());
    }

    if (chapters.isEmpty())
    {
        return {{QStringLiteral("[全文]"), 0, false}};
    }

    const qsizetype first_offset = chapters.first().offset;
    if (QStringView(text).left(first_offset).trimmed().isEmpty())
    {
        chapters.first().offset = 0;
    }
    else
    {
        chapters.prepend({QStringLiteral("[前言]"), 0, false});
    }
    return chapters;
}

ChapterPosition locate(const QList<ChapterInfo>& chapters, qsizetype text_offset)
{
    if (chapters.isEmpty())
    {
        return {};
    }
    const auto next = std::upper_bound(
        chapters.begin(), chapters.end(), text_offset, [](qsizetype offset, const ChapterInfo& chapter) { return offset < chapter.offset; });
    const auto index = std::max<qsizetype>(0, std::distance(chapters.begin(), next) - 1);
    return {static_cast<int>(index), std::max<qsizetype>(0, text_offset - chapters[index].offset)};
}

}    // namespace parser
}    // namespace txtreader
