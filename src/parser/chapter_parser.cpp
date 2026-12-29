#include "chapter_parser.h"

#include <algorithm>
#include <optional>

#include <QRegularExpression>
#include <QSet>

#include "../../log.h"
#include "legacy_progress.h"

namespace txtreader
{
namespace parser
{

// 目录和正文里常把同一个标题连写两遍，间隔小于该字符数时只保留第一个。
static constexpr qsizetype kDuplicateTitleDistance = 50;

// 粘在正文末尾的标题，标题文字不超过该长度，之后必须换行。带句读的是正文，例如"准备注解第二章。"。
static constexpr int kMaxGluedTitleLength = 30;
static constexpr int kMaxPrefixLength = 30;
// 两个标题之间的正文少于该字数时，认为是同一章。全书各章都短时，界线降为平均字数的几分之一。
static constexpr qsizetype kMinChapterLength = 200;
static constexpr qsizetype kMinChapterFraction = 4;
// 后面没有标题可以参照时，章节号一次最多跳过这么多。
static constexpr qint64 kMaxNumberStep = 20;

static QString number_pattern() { return QStringLiteral("[0-9０-９零〇一二两三四五六七八九十百千万]+"); }

static QString chapter_number_pattern() { return "第" + number_pattern() + "章"; }

// 章节号要在行首，或跟在"第一卷 "、"【书名】"这类前缀之后，避免把正文里提到的章节当成标题。
static QString chapter_heading_pattern()
{
    return QStringLiteral("(?:[^\\r\\n]{0,%1}[ \\t　卷部集篇】》\\])）:：·.、])?").arg(kMaxPrefixLength) + chapter_number_pattern() +
           QStringLiteral("[^\\r\\n]*");
}

// 上一版的默认规则，配置文件里可能还存着它。
static QString previous_default_chapter_regex() { return "^" + chapter_heading_pattern(); }

static QString default_rule(const QString& heading)
{
    // "第几回"和"番外"等要独占一行或后接分隔符，正文里也有"第一回合""番外的故事"这样的句子。
    return "^(?:" + heading + "|[ \\t　]*(?:第" + number_pattern() +
           "回(?=[ \\t　:：]|$)[^\\r\\n]*|(?:序章|楔子|引子|尾声|终章|后记|番外篇?[0-9０-９一二三四五六七八九十]{0,3})"
           "(?:[ \\t　:：][^\\r\\n]{0,30})?$))";
}

QString default_chapter_regex()
{
    static const QString regex = default_rule(chapter_heading_pattern());
    return regex;
}

bool is_former_default_chapter_regex(const QString& regex)
{
    return regex == legacy_default_chapter_regex() || regex == previous_default_chapter_regex();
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

static qint64 digit_value(QChar ch)
{
    static const QString digits = QStringLiteral("零一二三四五六七八九");
    if (ch.isDigit())
    {
        return ch.digitValue();
    }
    if (ch == QChar(u'〇'))
    {
        return 0;
    }
    return ch == QChar(u'两') ? 2 : digits.indexOf(ch);
}

static qint64 parse_number(QStringView text)
{
    constexpr qint64 limit = 100'000'000;
    qint64 total = 0;      // 已经结算的"万"以上部分
    qint64 section = 0;    // 当前"万"以内的部分
    qint64 number = 0;
    for (const QChar ch : text)
    {
        const qint64 unit = ch == QChar(u'十') ? 10 : ch == QChar(u'百') ? 100 : ch == QChar(u'千') ? 1000 : 0;
        if (unit != 0)
        {
            section += std::max<qint64>(number, 1) * unit;
            number = 0;
        }
        else if (ch == QChar(u'万'))
        {
            total = (total + section + number) * 10000;
            section = number = 0;
        }
        else
        {
            number = (number * 10) + digit_value(ch);    // "一二三"和"123"都逐位累加
        }
        if (total > limit || number > limit)
        {
            return limit;
        }
    }
    return total + section + number;
}

struct numbered_heading
{
    ChapterInfo chapter;
    qint64 number = 0;
};

static std::optional<qint64> chapter_number(const QString& title)
{
    static const QRegularExpression number("第(" + number_pattern() + ")章");
    const auto match = number.match(title);
    return match.hasMatch() ? std::optional<qint64>(parse_number(match.capturedView(1))) : std::nullopt;
}

// 章节号最长的递增序列。正文里提到的其他章节接不上号，会被排除。
static QList<numbered_heading> longest_increasing(const QList<numbered_heading>& headings)
{
    QList<qsizetype> tails;    // tails[n] 是长度为 n+1 的序列里，末尾章节号最小的那一个
    QList<qsizetype> previous(headings.size(), -1);
    for (qsizetype i = 0; i < headings.size(); ++i)
    {
        const auto position = std::lower_bound(
            tails.begin(), tails.end(), headings[i].number, [&](qsizetype index, qint64 number) { return headings[index].number < number; });
        if (position != tails.begin())
        {
            previous[i] = *std::prev(position);
        }
        if (position == tails.end())
        {
            tails.append(i);
        }
        else
        {
            *position = i;
        }
    }
    QList<numbered_heading> result;
    for (qsizetype i = tails.isEmpty() ? -1 : tails.last(); i != -1; i = previous[i])
    {
        result.prepend(headings[i]);
    }
    return result;
}

// 标题所在行之后、下一个标题之前的正文字数。
static qsizetype body_length(const QString& text, qsizetype heading_offset, qsizetype end, qsizetype limit)
{
    const qsizetype newline = text.indexOf('\n', heading_offset);
    if (newline == -1 || newline >= end)
    {
        return 0;
    }
    qsizetype count = 0;
    for (const QChar ch : QStringView(text).mid(newline, end - newline))
    {
        if (!ch.isSpace() && ++count == limit)
        {
            break;
        }
    }
    return count;
}

// 作者常在章节前后留言"第二章到，求月票"，还有重复的标题和书前的目录，它们之间几乎没有正文。
// 这样相邻的两个标题只留一个：优先留接得上全书编号的，否则留后面那个，因为正文跟在它后面。
static QList<ChapterInfo> merge_short_chapters(const QString& text, const QList<ChapterInfo>& chapters)
{
    const auto short_body = [&text](const ChapterInfo& chapter, const ChapterInfo& next)
    { return body_length(text, chapter.offset, next.offset, kMinChapterLength) < kMinChapterLength; };
    if (std::adjacent_find(chapters.cbegin(), chapters.cend(), short_body) == chapters.cend())
    {
        return chapters;
    }

    QList<qsizetype> lengths;
    QList<numbered_heading> numbered;
    qsizetype total = 0;
    qsizetype threshold = 0;
    for (qsizetype i = 0; i < chapters.size(); ++i)
    {
        const qsizetype limit = threshold == kMinChapterLength ? threshold : text.size();
        const qsizetype end = i + 1 < chapters.size() ? chapters[i + 1].offset : text.size();
        lengths.append(body_length(text, chapters[i].offset, end, limit));
        total += lengths.last();
        threshold = std::min(kMinChapterLength, total / chapters.size() / kMinChapterFraction);
        if (const auto number = chapter_number(chapters[i].title))
        {
            numbered.append({chapters[i], *number});
        }
    }

    QSet<qsizetype> in_sequence;
    for (const numbered_heading& heading : longest_increasing(numbered))
    {
        in_sequence.insert(heading.chapter.offset);
    }

    QList<ChapterInfo> result;
    qsizetype length = 0;    // result 最后一章目前的正文字数
    for (qsizetype i = 0; i < chapters.size(); ++i)
    {
        if (!result.isEmpty() && length < threshold)
        {
            const ChapterInfo& previous = result.last();
            const bool same_number = chapter_number(previous.title) && chapter_number(previous.title) == chapter_number(chapters[i].title);
            if (same_number || (in_sequence.contains(previous.offset) && !in_sequence.contains(chapters[i].offset)))
            {
                length += lengths[i];
                continue;
            }
            result.removeLast();
        }
        result.append(chapters[i]);
        length = lengths[i];
    }
    return result;
}

static bool is_heading_line(const QString& text, qsizetype position)
{
    static const QRegularExpression heading = compile(default_chapter_regex());
    const qsizetype line_start = text.lastIndexOf('\n', position) + 1;
    const qsizetype newline = text.indexOf('\n', position);
    const qsizetype line_end = newline == -1 ? text.size() : newline;
    return heading.match(QStringView(text).mid(line_start, line_end - line_start)).hasMatch();    // 只传这一行，否则每次都会检查全文的编码
}

// 有些文件丢了换行，标题粘在上一段末尾。只在行首标题的章节号之间有空缺时，用它们填补。
static QList<ChapterInfo> fill_with_glued_headings(const QString& text, const QList<ChapterInfo>& chapters)
{
    static const QRegularExpression glued("(?<=[^\\n])第(" + number_pattern() + QStringLiteral(")章(?![。，、；？！…”’》）])[^\\n]{0,%1}(?<![。，、；])$").arg(kMaxGluedTitleLength),
                                          QRegularExpression::MultilineOption);

    QList<numbered_heading> anchors;
    for (const ChapterInfo& chapter : chapters)
    {
        if (const auto number = chapter_number(chapter.title))
        {
            anchors.append({chapter, *number});
        }
    }

    qsizetype consecutive = 0;
    while (consecutive < anchors.size() && anchors[consecutive].number == consecutive + 1)
    {
        ++consecutive;
    }

    QList<ChapterInfo> result = chapters;
    const qsizetype start = consecutive == 0 ? 0 : anchors[consecutive - 1].chapter.offset;
    auto it = glued.globalMatch(text, start);
    qint64 lower = consecutive;
    for (qsizetype i = consecutive; i <= anchors.size() && it.hasNext(); ++i)
    {
        const bool has_next = i < anchors.size();
        const qsizetype end = has_next ? anchors[i].chapter.offset : text.size();
        const bool bounded = has_next && anchors[i].number > lower;
        QList<numbered_heading> candidates;
        while (it.hasNext() && it.peekNext().capturedStart(0) < end)
        {
            const auto match = it.next();
            const qint64 number = parse_number(match.capturedView(1));
            const bool fills_gap = number > lower && (!bounded || number < anchors[i].number);
            if (fills_gap && !is_heading_line(text, match.capturedStart(0)))
            {
                candidates.append({{match.captured(0).trimmed(), match.capturedStart(0)}, number});
            }
        }
        qint64 last = lower;
        for (const numbered_heading& heading : longest_increasing(candidates))
        {
            if (!bounded && heading.number - last > kMaxNumberStep)
            {
                break;
            }
            result.append(heading.chapter);
            last = heading.number;
        }
        if (has_next)
        {
            lower = anchors[i].number;
        }
    }
    if (result.size() == chapters.size())
    {
        return result;
    }
    std::sort(result.begin(), result.end(), [](const ChapterInfo& lhs, const ChapterInfo& rhs) { return lhs.offset < rhs.offset; });
    return result;
}

static bool prefer_line_filter(QStringView text)
{
    const auto sample = text.left(4096);
    const bool dense = sample.count(u'第') >= 32 || sample.count(u'\n') >= 512;
    return !dense && text.isValidUtf16();
}

QList<ChapterInfo> parse_chapters(const QString& text, const QString& regex, const std::atomic_bool& cancelled)
{
    QList<ChapterInfo> chapters;
    if (text.isEmpty() || cancelled)
    {
        return chapters;
    }

    static const QString chapter_lookahead = QStringLiteral("(?=.{0,%1}第)").arg(kMaxPrefixLength + 1);
    static const QRegularExpression default_pattern = compile(default_rule(chapter_lookahead + chapter_heading_pattern()));
    const bool use_default = regex == default_chapter_regex();
    const auto append = [&chapters](const QRegularExpressionMatch& match, qsizetype offset)
    {
        const ChapterInfo chapter{match.captured(0).trimmed(), offset + match.capturedStart(0)};
        if (!chapter.title.isEmpty() && !repeats_previous(chapters, chapter))
        {
            chapters.append(chapter);
        }
    };

    if (use_default && prefer_line_filter(text))
    {
        for (qsizetype pos = 0; pos < text.size() && !cancelled;)
        {
            const auto newline = text.indexOf(u'\n', pos);
            const auto end = newline < 0 ? text.size() : newline;
            const auto line = QStringView(text).mid(pos, end - pos);
            const auto trimmed = line.trimmed();
            if (line.contains(u'第') || (!trimmed.isEmpty() && QStringLiteral("序楔引尾终后番").contains(trimmed.front())))
            {
                const auto match = default_pattern.match(line);
                if (match.hasMatch())
                {
                    append(match, pos);
                }
            }
            pos = end + 1;
        }
    }
    else if (const auto pattern = use_default ? default_pattern : compile(regex); pattern.isValid())
    {
        auto it = pattern.globalMatch(text);
        while (!cancelled && it.hasNext())
        {
            append(it.next(), 0);
        }
    }
    else
    {
        LOG_ERROR("invalid chapter regex {}: {}", regex.toStdString(), pattern.errorString().toStdString());
    }

    if (cancelled)
    {
        return {};
    }
    if (use_default)    // 自定义规则完全按用户写的来
    {
        chapters = fill_with_glued_headings(text, merge_short_chapters(text, chapters));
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
