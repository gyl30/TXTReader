#include "reading_layout.h"

#include <QFontMetricsF>
#include <QTextBoundaryFinder>
#include <algorithm>
#include <tuple>
#include <utility>

using txtreader::parser::ChapterPosition;

static constexpr qsizetype kBlockSize = 8192;
static constexpr qsizetype kParagraphGroupSize = 1024;
static constexpr int kBlockParagraphs = 128;
static constexpr qsizetype kMaxHeadingLength = 60;
static constexpr std::size_t kMaxSnapshots = 16;
static const QString kIndent = QStringLiteral("　　");

// 较短的章节整章实测，更长的只实测视口附近，其余使用估算高度。
static bool is_fully_measured(const reading_block& block) { return block.content.view().size() <= kBlockSize; }

std::vector<paragraph_layout>::const_iterator block_layout::at_y(qreal y) const
{
    const auto it = std::upper_bound(paragraphs.begin(), paragraphs.end(), y, [](qreal value, const auto& para) { return value < para.y; });
    return it == paragraphs.begin() ? it : std::prev(it);
}

const paragraph_layout& block_layout::at_offset(qsizetype offset) const
{
    const auto it =
        std::upper_bound(paragraphs.begin(), paragraphs.end(), offset, [](qsizetype value, const auto& para) { return value < para.source_offset; });
    return it == paragraphs.begin() ? *it : *std::prev(it);
}

void reading_layout::clear()
{
    blocks_.clear();
    cache_.clear();
    snapshots_.clear();
}

void reading_layout::set_style(const reading_style& style, qreal width)
{
    remember_heights();
    // 调整窗口时只留最近的四个分块供回切，避免每个中间宽度各占一份精排结果。
    const auto capacity = cache_.maxCost();
    cache_.setMaxCost(4);
    cache_.setMaxCost(capacity);
    style_ = style;
    width_ = width;
    heading_font_ = style.font;
    heading_font_.setWeight(QFont::Normal);
    const QFontMetricsF metrics(style.font);
    line_height_ = metrics.height() * style.line_spacing;
    chars_per_line_ = std::max(1, int(width / std::max(1.0, metrics.horizontalAdvance("国"))));

    const auto known = take_heights();
    auto record = known.begin();
    for (auto& block : blocks_)
    {
        const auto key = std::tie(block.chapter_index, block.start);
        while (record != known.end() && std::tie(record->chapter_index, record->start) < key)
        {
            ++record;
        }
        if (record != known.end() && std::tie(record->chapter_index, record->start) == key)
        {
            block.height = record->height;
            block.measured = true;
        }
        else
        {
            initialize_height(block);
        }
    }
    index_heights();
}

// 缩放和调整窗口常在几种排版间往返，记下实测高度后，返回时不必重排视口外的章节。
// 字体相同而屏幕或字库变化时行高会变，因此行高也参与匹配。
void reading_layout::remember_heights()
{
    if (blocks_.isEmpty())
    {
        return;
    }
    height_snapshot snapshot{style_.font, line_height_, style_.line_spacing, width_, layout_id_, {}};
    for (const auto& block : blocks_)
    {
        if (block.measured && is_fully_measured(block))
        {
            snapshot.records.push_back({block.chapter_index, block.start, block.height});
        }
    }
    if (snapshots_.size() == kMaxSnapshots)
    {
        snapshots_.erase(snapshots_.begin());
    }
    snapshots_.push_back(std::move(snapshot));
}

std::vector<height_snapshot::record> reading_layout::take_heights()
{
    const auto it = std::find_if(
        snapshots_.begin(),
        snapshots_.end(),
        [this](const auto& snapshot)
        {
            return snapshot.font == style_.font && snapshot.line_height == line_height_ && snapshot.line_spacing == style_.line_spacing &&
                   snapshot.width == width_;
        });
    if (it == snapshots_.end())
    {
        layout_id_ = next_layout_id_++;
        return {};
    }
    layout_id_ = it->layout_id;
    auto records = std::move(it->records);
    snapshots_.erase(it);
    return records;
}

static bool is_space(QChar ch)
{
    // U+3000 之后没有空白字符，汉字不必查 Unicode 属性表。
    return ch.unicode() <= 0x3000 && ch.isSpace();
}

static QStringView trim(QStringView text)
{
    const auto* first = text.begin();
    const auto* last = text.end();
    while (first != last && is_space(*first))
    {
        ++first;
    }
    while (first != last && is_space(*std::prev(last)))
    {
        --last;
    }
    return {first, last};
}

// 短段在内联循环中就能找到换行，省去逐段调用库函数；长段仍由库函数查找。
static qsizetype find_line_end(QStringView content, qsizetype pos)
{
    constexpr qsizetype short_line = 16;
    const auto* const text = content.utf16();
    const auto limit = std::min(content.size(), pos + short_line);
    for (; pos < limit; ++pos)
    {
        if (text[pos] == u'\n')
        {
            return pos;
        }
    }
    const auto found = content.indexOf(u'\n', pos);
    return found < 0 ? content.size() : found;
}

// 这些字符两两之间必为字素边界。范围避开了控制符、组合符、代理项和零宽字符，未列出的字符交给 Qt 判断。
static bool is_simple(QChar ch)
{
    const auto code = ch.unicode();
    return (code >= 0x20 && code <= 0x7e) || (code >= 0x2010 && code <= 0x2027) || (code >= 0x3000 && code <= 0x3029) ||
           (code >= 0x3400 && code <= 0x9fff) || (code >= 0xff01 && code <= 0xff60);
}

static bool is_split_mark(QChar ch) { return ch.isSpace() || QStringView(u"。！？.!?").contains(ch); }

// 过长的单段优先在句末或空格后换行，否则退到附近的字素边界。
static qsizetype split_paragraph(QStringView text)
{
    constexpr qsizetype context = 64;
    // 普通文字逐字回看即可，遇到其他字符再从头按字素查找。
    auto pos = kBlockSize;
    while (pos > kBlockSize - context && is_simple(text[pos]) && is_simple(text[pos - 1]))
    {
        if (is_split_mark(text[pos - 1]))
        {
            return pos;
        }
        --pos;
    }
    if (pos == kBlockSize - context)
    {
        return kBlockSize;
    }

    const QString sample = text.mid(kBlockSize - context, context * 2).toString();
    QTextBoundaryFinder finder(QTextBoundaryFinder::Grapheme, sample);
    finder.setPosition(context);
    const auto nearest = finder.isAtBoundary() ? context : finder.toPreviousBoundary();
    for (auto i = nearest; i > 0; i = finder.toPreviousBoundary())
    {
        if (is_split_mark(sample.at(i - 1)))
        {
            return kBlockSize - context + i;
        }
    }
    const auto split = kBlockSize - context + std::max<qsizetype>(0, nearest);
    return text.at(split).isLowSurrogate() ? split - 1 : split;
}

void reading_layout::insert_chapter(int chapter_index, const txtreader::parser::ChapterText& chapter_text, bool has_heading, bool prepend)
{
    const auto content = chapter_text.view();
    const auto group_size = std::clamp<qsizetype>(content.size() / kBlockParagraphs, kParagraphGroupSize, 2 * kParagraphGroupSize);
    QList<reading_block> chapter;
    reading_block* block = nullptr;
    for (qsizetype pos = 0; pos < content.size();)
    {
        const auto end = find_line_end(content, pos);
        auto text = trim(content.mid(pos, end - pos));
        pos = end + 1;
        bool continuation = false;
        while (!text.isEmpty())
        {
            const qsizetype offset = text.data() - content.data();
            const bool continues = text.size() > 2 * kBlockSize;
            const auto length = continues ? split_paragraph(text) : text.size();
            if (!block || block->paragraph_count >= kBlockParagraphs || offset + length - block->start > group_size || continuation ||
                continues)
            {
                const bool heading = has_heading && !block && text.size() <= kMaxHeadingLength;
                chapter.append({chapter_index, chapter_text, offset, offset, 0, heading, continuation});
                block = &chapter.last();
            }
            ++block->paragraph_count;
            block->end = offset + length;
            block->continues = continues;
            text = text.mid(length);
            continuation = true;
        }
    }
    if (chapter.isEmpty())
    {
        chapter.append({chapter_index, chapter_text});
    }
    for (auto& item : chapter)
    {
        initialize_height(item);
    }
    if (prepend)
    {
        for (auto it = chapter.rbegin(); it != chapter.rend(); ++it)
        {
            blocks_.prepend(std::move(*it));
        }
    }
    else
    {
        blocks_.append(std::move(chapter));
    }
    index_heights();
}

void reading_layout::trim_before(qreal top)
{
    if (blocks_.isEmpty() || top <= 0)
    {
        return;
    }
    auto first = index_at(top);
    if (first && block_top(first) >= top)
    {
        --first;
    }
    first = std::lower_bound(blocks_.cbegin(), blocks_.cbegin() + first, blocks_[first].chapter_index,
                             [](const auto& block, int chapter) { return block.chapter_index < chapter; }) - blocks_.cbegin();
    if (first > 0)
    {
        blocks_.remove(0, first);
        index_heights();
    }
}

void reading_layout::trim_after(qreal bottom)
{
    if (blocks_.isEmpty() || bottom >= height())
    {
        return;
    }
    const auto last = index_at(bottom);
    const auto end = std::upper_bound(blocks_.cbegin() + last, blocks_.cend(), blocks_[last].chapter_index,
                                      [](int chapter, const auto& block) { return chapter < block.chapter_index; });
    blocks_.resize(end - blocks_.cbegin());
}

qreal reading_layout::height() const { return block_top(blocks_.size()); }

// 树状数组按块维护高度，视口内的估算值变成实测值时只更新其祖先。
void reading_layout::index_heights()
{
    for (auto& block : blocks_)
    {
        block.cumulative = block.height;
    }
    for (qsizetype i = 0; i < blocks_.size(); ++i)
    {
        const auto parent = i | (i + 1);
        if (parent < blocks_.size())
        {
            blocks_[parent].cumulative += blocks_[i].cumulative;
        }
    }
}

qreal reading_layout::block_top(qsizetype index) const
{
    qreal top = 0;
    for (; index > 0; index &= index - 1)
    {
        top += blocks_[index - 1].cumulative;
    }
    return top;
}

qsizetype reading_layout::index_at(qreal y) const
{
    qsizetype step = 1;
    while (step <= blocks_.size() / 2)
    {
        step *= 2;
    }
    qsizetype index = 0;
    for (; step; step /= 2)
    {
        const auto next = index + step;
        if (next < blocks_.size() && blocks_[next - 1].cumulative <= y)
        {
            y -= blocks_[next - 1].cumulative;
            index = next;
        }
    }
    return index;
}

QList<paragraph_text> reading_block::texts() const
{
    QList<paragraph_text> result;
    result.reserve(paragraph_count);
    const auto source = content.view();
    auto rest = source.mid(start, end - start);
    while (!rest.isEmpty())
    {
        const auto newline = rest.indexOf('\n');
        auto text = newline < 0 ? rest : rest.left(newline);
        rest = newline < 0 ? QStringView{} : rest.mid(newline + 1);
        const bool first = result.empty();
        if (!first || (!continuation && !continues))
        {
            text = text.trimmed();
        }
        if (text.isEmpty())
        {
            continue;
        }
        const QString indent = first && continuation ? QString{} : kIndent;
        QString line;
        line.reserve(indent.size() + text.size());
        line.append(indent).append(text);
        result.append({text.data() - source.data(), int(indent.size()), std::move(line)});
    }
    return result;
}

const block_layout& reading_layout::layout(const reading_block& block) const
{
    const auto key = qMakePair(layout_id_, block_key{block.chapter_index, block.start});
    if (const auto* cached = cache_.object(key))
    {
        return *cached;
    }
    auto result = std::make_unique<block_layout>();
    result->paragraphs.reserve(block.paragraph_count);
    for (const auto& para : block.texts())
    {
        const bool heading = block.heading && para.source_offset == block.start;
        auto layout = std::make_unique<QTextLayout>(para.text, heading ? heading_font_ : style_.font);
        QTextOption option;
        option.setWrapMode(QTextOption::WrapAtWordBoundaryOrAnywhere);
        layout->setTextOption(option);
        layout->setCacheEnabled(true);
        const qreal y = result->height;
        layout->beginLayout();
        while (true)
        {
            QTextLine line = layout->createLine();
            if (!line.isValid())
            {
                break;
            }
            line.setLineWidth(width_);
            line.setPosition(QPointF(0, result->height - y));
            result->text_right = qMax(result->text_right, line.naturalTextRect().right());
            result->height += line.height() * style_.line_spacing;
        }
        layout->endLayout();
        result->paragraphs.push_back({std::move(layout), para.source_offset, para.indent_length, heading, y});
        if (!block.continues)
        {
            result->height += style_.font.pointSizeF();
        }
    }
    auto* cached = result.release();
    cache_.insert(key, cached);
    return *cached;
}

void reading_layout::initialize_height(reading_block& block)
{
    block.measured = false;
    if (is_fully_measured(block))
    {
        block.height = layout(block).height;
        block.measured = true;
        return;
    }
    const auto lines = std::max<qsizetype>(block.paragraph_count, (block.end - block.start + chars_per_line_ - 1) / chars_per_line_);
    block.height = lines * line_height_ + (block.paragraph_count - int(block.continues)) * style_.font.pointSizeF();
}

bool reading_layout::measure(qsizetype index)
{
    auto& block = blocks_[index];
    if (block.measured)
    {
        return false;
    }
    const auto estimate = block.height;
    block.height = layout(block).height;
    block.measured = true;
    const auto delta = block.height - estimate;
    if (delta == 0)
    {
        return false;
    }
    for (auto i = index; i < blocks_.size(); i |= i + 1)
    {
        blocks_[i].cumulative += delta;
    }
    return true;
}

// 前后各预排一屏，实测高度替代估算时保持当前块在视口中的位置。
qreal reading_layout::prepare_viewport(qreal top, int height)
{
    if (blocks_.isEmpty())
    {
        return top;
    }
    const bool at_end = top > 0 && top + 0.5 >= this->height() - height;
    const auto index = at_end ? blocks_.size() - 1 : index_at(top);
    auto& anchor = blocks_[index];
    qreal offset = top - block_top(index);
    const qreal old_height = anchor.height;
    const bool changed = measure(index);
    if (changed && old_height > 0)
    {
        offset *= anchor.height / old_height;
    }
    if (at_end)
    {
        offset = anchor.height - height;
    }
    return prepare_neighbors(index, offset, height);
}

qreal reading_layout::prepare_neighbors(qsizetype index, qreal offset, int height)
{
    const auto& anchor = blocks_[index];
    qreal above = offset;
    auto first = index;
    while (first > 0 && above < height)
    {
        auto& previous = blocks_[--first];
        measure(first);
        above += previous.height;
    }
    qreal below = anchor.height - offset;
    for (auto i = index + 1; i < blocks_.size() && below < 2 * height; ++i)
    {
        measure(i);
        below += blocks_[i].height;
    }
    return block_top(index) + offset;
}

qreal reading_layout::top_for_position(const ChapterPosition& position, int viewport_height, qreal viewport_offset)
{
    auto it = std::upper_bound(
        blocks_.begin(),
        blocks_.end(),
        position,
        [](const auto& pos, const auto& block)
        { return pos.chapter_index < block.chapter_index || (pos.chapter_index == block.chapter_index && pos.offset < block.start); });
    if (it != blocks_.begin() && std::prev(it)->chapter_index == position.chapter_index)
    {
        --it;
    }
    if (it == blocks_.end() || it->chapter_index != position.chapter_index)
    {
        return 0;
    }
    if (!it->paragraph_count)
    {
        return block_top(it - blocks_.begin()) - viewport_offset;
    }
    measure(it - blocks_.begin());
    const auto& para = layout(*it).at_offset(position.offset);
    const auto offset = std::clamp<qsizetype>(position.offset - para.source_offset, 0, para.text_layout->text().size() - para.indent_length);
    const auto line = para.text_layout->lineForTextPosition(int(offset) + para.indent_length);
    const qreal y = para.y + (offset && line.isValid() ? line.y() : 0);
    return prepare_neighbors(it - blocks_.begin(), y - viewport_offset, viewport_height);
}
