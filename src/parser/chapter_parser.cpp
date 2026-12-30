#include "chapter_parser.h"

#include <algorithm>
#include <optional>

#include <QRegularExpression>
#include <QSet>

#include "../../log.h"
#include "../encoding/utf16.h"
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

// "第几回"和"番外"等要独占一行或后接分隔符，正文里也有"第一回合""番外的故事"这样的句子。
static QString special_heading_pattern()
{
    return "[ \\t　]*(?:第" + number_pattern() +
           "回(?=[ \\t　:：]|$)[^\\r\\n]*|(?:序章|楔子|引子|尾声|终章|后记|番外篇?[0-9０-９一二三四五六七八九十]{0,3})"
           "(?:[ \\t　:：][^\\r\\n]{0,30})?$)";
}

QString default_chapter_regex()
{
    static const QString regex = "^(?:" + chapter_heading_pattern() + "|" + special_heading_pattern() + ")";
    return regex;
}

bool is_former_default_chapter_regex(const QString& regex)
{
    return regex == legacy_default_chapter_regex() || regex == previous_default_chapter_regex();
}

static const QRegularExpression& compile(const QString& regex)
{
    thread_local QRegularExpression pattern(QString(), QRegularExpression::MultilineOption);
    if (pattern.pattern() != regex)
    {
        pattern.setPattern(regex);
    }
    return pattern;
}

QString chapter_regex_error(const QString& regex)
{
    if (regex.isEmpty())
    {
        return QStringLiteral("正则表达式为空");
    }
    const auto& compiled = compile(regex);
    return compiled.isValid() ? QString() : compiled.errorString();
}

// 默认规则要逐行检查全书，以下几个函数直接识别其中的固定结构，含义与上面的正则一致。
static bool is_number_char(QChar ch)
{
    switch (ch.unicode())
    {
        case u'零': case u'〇': case u'一': case u'二': case u'两': case u'三': case u'四': case u'五': case u'六':
        case u'七': case u'八': case u'九': case u'十': case u'百': case u'千': case u'万':
            return true;
        default:
            return (ch >= u'0' && ch <= u'9') || (ch >= u'０' && ch <= u'９');
    }
}

static bool is_blank(QChar ch) { return ch == u' ' || ch == u'\t' || ch == u'　'; }

// position 处是"第"。后面是数字和 unit 时返回数字部分，否则为空。
static QStringView number_at(QStringView text, qsizetype position, QChar unit)
{
    const qsizetype begin = position + 1;
    qsizetype end = begin;
    while (end < text.size() && is_number_char(text[end]))
    {
        ++end;
    }
    return end > begin && end < text.size() && text[end] == unit ? text.mid(begin, end - begin) : QStringView();
}

struct chapter_mark
{
    qsizetype start = 0;
    QStringView number;

    qsizetype end() const { return start + number.size() + 2; }
};

// 从 from 开始的第一处"第几章"。
static std::optional<chapter_mark> find_chapter_mark(QStringView text, qsizetype from = 0)
{
    for (qsizetype start = text.indexOf(u'第', from); start >= 0; start = text.indexOf(u'第', start + 1))
    {
        if (const auto number = number_at(text, start, u'章'); !number.isEmpty())
        {
            return chapter_mark{start, number};
        }
    }
    return std::nullopt;
}

// 正则按码点计数，一对代理项算一个字。
static bool exceeds_length(QStringView text, qsizetype limit)
{
    return text.size() > limit && text.size() - std::count_if(text.begin(), text.end(), [](QChar ch) { return ch.isLowSurrogate(); }) > limit;
}

static bool is_chapter_heading(QStringView line)
{
    const auto head = line.left((kMaxPrefixLength * 2) + 2);    // 前缀最多是这么多代理对，再加分隔符和"第"
    for (qsizetype start = 0; start < head.size(); ++start)
    {
        if (head[start] != u'第' || number_at(line, start, u'章').isEmpty())
        {
            continue;
        }
        if (start == 0)
        {
            return true;
        }
        const auto prefix = head.left(start - 1);
        if (QStringView(u" \t　卷部集篇】》])）:：·.、").contains(head[start - 1]) && !prefix.contains(u'\r') &&
            !exceeds_length(prefix, kMaxPrefixLength))
        {
            return true;
        }
    }
    return false;
}

static bool is_special_heading(QStringView line)
{
    const auto start = std::find_if_not(line.begin(), line.end(), is_blank) - line.begin();
    if (start == line.size())
    {
        return false;
    }
    switch (line[start].unicode())
    {
        case u'第':
        {
            const auto number = number_at(line, start, u'回');
            const auto rest = line.mid(start + number.size() + 2);
            return !number.isEmpty() && (rest.isEmpty() || is_blank(rest.front()) || rest.front() == u':' || rest.front() == u'：');
        }
        case u'序': case u'楔': case u'引': case u'尾': case u'终': case u'后': case u'番':
        {
            static const QRegularExpression pattern("^" + special_heading_pattern());
            return pattern.match(line).hasMatch();
        }
        default:
            return false;
    }
}

static QString title_head(const QString& title)
{
    const auto mark = find_chapter_mark(title);
    return mark ? title.mid(mark->start, mark->end() - mark->start) : title.simplified();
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
    const auto mark = find_chapter_mark(title);
    return mark ? std::optional<qint64>(parse_number(mark->number)) : std::nullopt;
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

// U+3000 之后没有空白字符，汉字不必查 Unicode 属性表。
static bool is_space(QChar ch) { return ch <= u'\u3000' && ch.isSpace(); }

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
        if (!is_space(ch) && ++count == limit)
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

    struct chapter_stats
    {
        qsizetype length;
        std::optional<qint64> number;
    };
    QList<chapter_stats> stats;
    stats.reserve(chapters.size());
    bool ordered = true;
    qsizetype total = 0;
    qsizetype threshold = 0;
    for (qsizetype i = 0; i < chapters.size(); ++i)
    {
        const qsizetype limit = threshold == kMinChapterLength ? threshold : text.size();
        const qsizetype end = i + 1 < chapters.size() ? chapters[i + 1].offset : text.size();
        stats.append({body_length(text, chapters[i].offset, end, limit), chapter_number(chapters[i].title)});
        total += stats.last().length;
        threshold = std::min(kMinChapterLength, total / chapters.size() / kMinChapterFraction);
        if (!stats.last().number || (i > 0 && stats[i - 1].number >= stats.last().number))
        {
            ordered = false;
        }
    }
    if (threshold == 0)
    {
        return chapters;
    }

    QSet<qsizetype> in_sequence;
    if (!ordered)
    {
        QList<numbered_heading> numbered;
        for (qsizetype i = 0; i < chapters.size(); ++i)
        {
            if (const auto number = stats[i].number)
            {
                numbered.append({chapters[i], *number});
            }
        }
        for (const numbered_heading& heading : longest_increasing(numbered))
        {
            in_sequence.insert(heading.chapter.offset);
        }
    }

    QList<ChapterInfo> result;
    qsizetype last = 0;
    qsizetype length = 0;    // result 最后一章目前的正文字数
    for (qsizetype i = 0; i < chapters.size(); ++i)
    {
        if (!result.isEmpty() && length < threshold)
        {
            const ChapterInfo& previous = result.last();
            const bool same_number = stats[last].number && stats[last].number == stats[i].number;
            if (same_number || (in_sequence.contains(previous.offset) && !in_sequence.contains(chapters[i].offset)))
            {
                length += stats[i].length;
                continue;
            }
            result.removeLast();
        }
        result.append(chapters[i]);
        last = i;
        length = stats[i].length;
    }
    return result;
}

static bool is_heading_line(const QString& text, qsizetype position)
{
    const qsizetype line_start = text.lastIndexOf('\n', position) + 1;
    const qsizetype newline = text.indexOf('\n', position);
    const qsizetype line_end = newline == -1 ? text.size() : newline;
    const auto line = QStringView(text).mid(line_start, line_end - line_start);
    return is_chapter_heading(line) || is_special_heading(line);
}

struct glued_heading
{
    chapter_mark mark;
    qsizetype end = 0;
};

// 从 from 开始的第一处粘在正文后面、直到行尾的标题。
static std::optional<glued_heading> find_glued_heading(QStringView text, qsizetype from)
{
    for (auto mark = find_chapter_mark(text, from); mark; mark = find_chapter_mark(text, mark->end()))
    {
        const auto rest = text.mid(mark->end(), (kMaxGluedTitleLength * 2) + 1);
        const auto newline = rest.indexOf(u'\n');
        const auto title = newline < 0 ? rest : rest.left(newline);
        const bool after_text = mark->start > 0 && text[mark->start - 1] != u'\n';
        if (after_text && !exceeds_length(title, kMaxGluedTitleLength) &&
            (title.isEmpty() || (!QStringView(u"。，、；？！…”’》）").contains(title.front()) && !QStringView(u"。，、；").contains(title.back()))))
        {
            return glued_heading{*mark, mark->end() + title.size()};
        }
    }
    return std::nullopt;
}

// 有些文件丢了换行，标题粘在上一段末尾。只在行首标题的章节号之间有空缺时，用它们填补。
static QList<ChapterInfo> fill_with_glued_headings(const QString& text, const QList<ChapterInfo>& chapters)
{
    QList<numbered_heading> anchors;
    qint64 lower = 0;
    qsizetype start = 0;
    for (const ChapterInfo& chapter : chapters)
    {
        if (const auto number = chapter_number(chapter.title))
        {
            if (anchors.isEmpty() && *number == lower + 1)
            {
                lower = *number;
                start = chapter.offset;
            }
            else
            {
                anchors.append({chapter, *number});
            }
        }
    }

    QList<ChapterInfo> result = chapters;
    auto glued = find_glued_heading(text, start);
    for (qsizetype i = 0; i <= anchors.size() && glued; ++i)
    {
        const bool has_next = i < anchors.size();
        const qsizetype end = has_next ? anchors[i].chapter.offset : text.size();
        const bool bounded = has_next && anchors[i].number > lower;
        QList<numbered_heading> candidates;
        for (; glued && glued->mark.start < end; glued = find_glued_heading(text, glued->end))
        {
            const qsizetype offset = glued->mark.start;
            const qint64 number = parse_number(glued->mark.number);
            const bool fills_gap = number > lower && (!bounded || number < anchors[i].number);
            if (fills_gap && !is_heading_line(text, offset))
            {
                candidates.append({{text.mid(offset, glued->end - offset).trimmed(), offset}, number});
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

QList<ChapterInfo> parse_chapters(const QString& text, const QString& regex, const std::atomic_bool& cancelled)
{
    if (regex == default_chapter_regex() && !cancelled && !encoding::is_valid_utf16(text))
    {
        return {{QStringLiteral("[全文]"), 0, false}};
    }
    return index_decoded_text(text, regex, cancelled);
}

QList<ChapterInfo> index_decoded_text(const QString& text, const QString& regex, const std::atomic_bool& cancelled)
{
    QList<ChapterInfo> chapters;
    if (text.isEmpty() || cancelled)
    {
        return chapters;
    }

    const bool use_default = regex == default_chapter_regex();
    const auto append = [&chapters](const QString& title, qsizetype offset)
    {
        const ChapterInfo chapter{title.trimmed(), offset};
        if (!chapter.title.isEmpty() && !repeats_previous(chapters, chapter))
        {
            chapters.append(chapter);
        }
    };

    if (use_default)
    {
        qsizetype next_mark = text.indexOf(u'第');
        const bool has_numbered_mark = next_mark >= 0;
        for (qsizetype pos = 0; pos < text.size() && !cancelled;)
        {
            if (text[pos] == u'\n')
            {
                ++pos;
                continue;
            }
            if (pos + 1 < text.size() && text[pos + 1] == u'\n')
            {
                pos += 2;
                continue;
            }
            const auto newline = text.indexOf(u'\n', pos);
            const auto end = newline < 0 ? text.size() : newline;
            const auto line = QStringView(text).mid(pos, end - pos);
            if (next_mark >= 0 && next_mark < pos)
            {
                next_mark = text.indexOf(u'第', pos);
            }
            const bool has_mark = next_mark >= 0 && next_mark < end;
            if ((has_mark && is_chapter_heading(line)) || is_special_heading(line))
            {
                const auto carriage_return = line.indexOf(u'\r');
                append((carriage_return < 0 ? line : line.left(carriage_return)).toString(), pos);
            }
            pos = end + 1;
        }
        if (!cancelled)
        {
            chapters = merge_short_chapters(text, chapters);
            if (has_numbered_mark)
            {
                chapters = fill_with_glued_headings(text, chapters);
            }
        }
    }
    else if (const auto pattern = compile(regex); pattern.isValid())    // 自定义规则完全按用户写的来
    {
        auto it = pattern.globalMatch(text);
        while (!cancelled && it.hasNext())
        {
            const auto match = it.next();
            append(match.captured(0), match.capturedStart(0));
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
