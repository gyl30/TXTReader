#include <QPainter>
#include <QScrollBar>
#include <QTextOption>
#include <algorithm>
#include <utility>
#include <QtMath>
#include "log.h"
#include "novel_view.h"

using txtreader::parser::ChapterPosition;
using txtreader::parser::TextLine;

static const QString kIndent = QStringLiteral("　　");

// 离视口超过这么多屏的章节会被释放，滚动回来时重新加载。
static constexpr int kRetainedViewports = 5;

static constexpr qreal kMinimumMargin = 32.0;
static constexpr float kMatchTintOpacity = 0.28F;
// 自定义正则可能匹配到一整段正文，过长的首行不按标题排版。
static constexpr qsizetype kMaxHeadingLength = 60;

static inline bool selection_is_valid(const text_position& pos) { return pos.chapter_index != -1; }
static inline bool operator==(const text_position& lhs, const text_position& rhs)
{
    return lhs.chapter_index == rhs.chapter_index && lhs.paragraph_index == rhs.paragraph_index && lhs.char_index == rhs.char_index;
}
static inline bool operator!=(const text_position& lhs, const text_position& rhs) { return !(lhs == rhs); }
static inline bool operator<(const text_position& lhs, const text_position& rhs)
{
    if (lhs.chapter_index != rhs.chapter_index)
    {
        return lhs.chapter_index < rhs.chapter_index;
    }
    if (lhs.paragraph_index != rhs.paragraph_index)
    {
        return lhs.paragraph_index < rhs.paragraph_index;
    }
    return lhs.char_index < rhs.char_index;
}

static inline bool operator>(const text_position& lhs, const text_position& rhs) { return rhs < lhs; }
static inline bool operator<=(const text_position& lhs, const text_position& rhs) { return !(rhs < lhs); }
static inline bool operator>=(const text_position& lhs, const text_position& rhs) { return !(lhs < rhs); }

novel_view::novel_view(QWidget* parent) : QAbstractScrollArea(parent)
{
    verticalScrollBar()->setSingleStep(20);
    connect(verticalScrollBar(), &QScrollBar::valueChanged, this, &novel_view::on_scroll_value_changed);
    setVerticalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
}

void novel_view::set_reading_style(const reading_style& style)
{
    style_ = style;
    style_.font.setLetterSpacing(QFont::AbsoluteSpacing, style.letter_spacing);
    relayout_and_redraw();
}

void novel_view::set_background(const reading_background& background)
{
    background_ = background;
    viewport()->update();
}

void novel_view::update_column()
{
    const qreal available = qMax(1.0, viewport()->width() - (2 * kMinimumMargin));
    const qreal char_width = QFontMetricsF(style_.font).horizontalAdvance("国");
    // 取整数个字宽，否则不足一个字的余量会全部留在右侧，看起来偏左
    const int chars_per_line = qBound(1, qFloor(available / char_width), style_.max_chars_per_line);
    column_width_ = qCeil(char_width * chars_per_line);
    column_left_ = qFloor((viewport()->width() - column_width_) / 2);
}

void novel_view::clear_content()
{
    chapter_layouts_.clear();
    total_height_ = 0;
    pending_scroll_up_ = 0;
    clear_selection();
    update_scrollbar();
    viewport()->update();
}

void novel_view::prepend_chapter_content(int chapter_index, const QString& content, bool has_heading)
{
    chapter_layout new_layout;
    new_layout.chapter_index = chapter_index;
    layout_chapter(new_layout, content, has_heading);

    const qreal new_height = new_layout.height;
    const int old_scroll_value = verticalScrollBar()->value() - std::exchange(pending_scroll_up_, 0);

    for (auto& chapter_layout : chapter_layouts_)
    {
        chapter_layout.y += new_height;
    }
    total_height_ += new_height;
    chapter_layouts_.prepend(std::move(new_layout));

    viewport()->setUpdatesEnabled(false);
    update_scrollbar();
    verticalScrollBar()->setValue(old_scroll_value + qRound(new_height));
    trim_trailing_chapters();
    viewport()->setUpdatesEnabled(true);
    viewport()->update();
}

void novel_view::append_chapter_content(int chapter_index, const QString& content, bool has_heading)
{
    chapter_layout new_layout;
    new_layout.chapter_index = chapter_index;
    layout_chapter(new_layout, content, has_heading);

    new_layout.y = total_height_;
    total_height_ += new_layout.height;
    chapter_layouts_.append(std::move(new_layout));

    trim_leading_chapters();
    update_scrollbar();
    viewport()->update();
}

void novel_view::trim_leading_chapters()
{
    if (has_selection())
    {
        return;
    }
    const int scroll_value = verticalScrollBar()->value();
    const qreal keep_from = scroll_value - (kRetainedViewports * viewport()->height());
    qreal removed_height = 0;
    while (chapter_layouts_.size() > 1 && removed_height + chapter_layouts_.first().height < keep_from)
    {
        removed_height += chapter_layouts_.first().height;
        chapter_layouts_.removeFirst();
    }
    if (removed_height <= 0)
    {
        return;
    }
    for (auto& chapter_layout : chapter_layouts_)
    {
        chapter_layout.y -= removed_height;
    }
    total_height_ -= removed_height;
    verticalScrollBar()->setValue(scroll_value - qRound(removed_height));
}

void novel_view::trim_trailing_chapters()
{
    if (has_selection())
    {
        return;
    }
    const qreal keep_until = verticalScrollBar()->value() + ((kRetainedViewports + 1) * viewport()->height());
    const auto old_size = chapter_layouts_.size();
    while (chapter_layouts_.size() > 1 && chapter_layouts_.last().y > keep_until)
    {
        total_height_ -= chapter_layouts_.last().height;
        chapter_layouts_.removeLast();
    }
    if (chapter_layouts_.size() != old_size)
    {
        update_scrollbar();
    }
}

void novel_view::relayout_and_redraw()
{
    relayout_all_chapters();
    update_scrollbar();
    viewport()->update();
}

const chapter_layout* novel_view::find_chapter(int chapter_index) const
{
    const auto it = std::find_if(chapter_layouts_.begin(),
                                 chapter_layouts_.end(),
                                 [chapter_index](const chapter_layout& layout) { return layout.chapter_index == chapter_index; });
    return it == chapter_layouts_.end() ? nullptr : &*it;
}

bool novel_view::is_chapter_displayed(int chapter_index) const { return find_chapter(chapter_index) != nullptr; }

int novel_view::first_displayed_chapter_index() const { return chapter_layouts_.isEmpty() ? -1 : chapter_layouts_.first().chapter_index; }

int novel_view::last_displayed_chapter_index() const { return chapter_layouts_.isEmpty() ? -1 : chapter_layouts_.last().chapter_index; }

ChapterPosition novel_view::reading_position() const { return top_line().start; }

TextLine novel_view::top_line() const { return line_at(verticalScrollBar()->value()); }

// y 所在的那一行；落在行间空白处时取上面最近的一行。
TextLine novel_view::line_at(qreal y) const
{
    if (chapter_layouts_.isEmpty())
    {
        return {};
    }

    const auto chapter = std::find_if(chapter_layouts_.rbegin(),
                                      chapter_layouts_.rend(),
                                      [y](const chapter_layout& layout) { return layout.y <= y && !layout.paragraphs.isEmpty(); });
    if (chapter == chapter_layouts_.rend())
    {
        return {{chapter_layouts_.first().chapter_index, 0}, 0};
    }

    // 章节标题上方的留白算在标题那一行
    const auto below = std::find_if(
        chapter->paragraphs.begin(), chapter->paragraphs.end(), [&](const paragraph_layout& layout) { return chapter->y + layout.y > y; });
    const paragraph_layout& para = below == chapter->paragraphs.begin() ? *below : *std::prev(below);

    int start = 0;
    int length = 0;
    for (int i = 0; i < para.text_layout->lineCount(); ++i)
    {
        const QTextLine line = para.text_layout->lineAt(i);
        if (i > 0 && chapter->y + para.y + line.y() > y)
        {
            break;
        }
        start = line.textStart();
        length = line.textLength();
    }
    const int first = std::max(0, start - para.indent_length);
    const bool above_heading = below == chapter->paragraphs.begin();
    return {{chapter->chapter_index, above_heading ? 0 : para.source_offset + first}, start + length - para.indent_length - first};
}

qreal novel_view::line_top(const ChapterPosition& position) const
{
    const chapter_layout* chapter = find_chapter(position.chapter_index);
    if (chapter == nullptr)
    {
        return 0;
    }
    const auto para = std::find_if(chapter->paragraphs.rbegin(),
                                   chapter->paragraphs.rend(),
                                   [&position](const paragraph_layout& layout) { return layout.source_offset <= position.offset; });
    if (para == chapter->paragraphs.rend())
    {
        return chapter->y;
    }
    const qsizetype offset_in_paragraph = position.offset - para->source_offset;
    if (offset_in_paragraph == 0)
    {
        // 章节开头连同标题上方的留白一起显示
        return std::next(para) == chapter->paragraphs.rend() ? chapter->y : chapter->y + para->y;
    }
    const qsizetype char_index = std::min(offset_in_paragraph + para->indent_length, para->text_layout->text().size());
    const QTextLine line = para->text_layout->lineForTextPosition(static_cast<int>(char_index));
    return chapter->y + para->y + (line.isValid() ? line.y() : 0);
}

bool novel_view::scroll_to(qreal y)
{
    const int target = qCeil(y);
    verticalScrollBar()->setValue(target);
    return target <= verticalScrollBar()->maximum();
}

bool novel_view::scroll_to_top(const ChapterPosition& position) { return scroll_to(line_top(position)); }

bool novel_view::scroll_to_center(const ChapterPosition& position) { return scroll_to(line_top(position) - (viewport()->height() / 2.0)); }

void novel_view::paintEvent(QPaintEvent* event)
{
    QPainter painter(viewport());
    painter.setRenderHint(QPainter::TextAntialiasing);
    painter.fillRect(event->rect(), background_.color);

    const QRect& visible_rect = event->rect();
    const int scroll_y = verticalScrollBar()->value();

    painter.setClipRect(visible_rect.adjusted(0, -20, 0, 20));

    const text_position selection_start_pos = std::min(selection_start_, selection_end_);
    const text_position selection_end_pos = std::max(selection_start_, selection_end_);
    const bool selection_visible = has_selection();

    for (const auto& chapter : chapter_layouts_)
    {
        qreal chapter_top_y = chapter.y - scroll_y;
        QRectF chapter_rect(0, chapter_top_y, viewport()->width(), chapter.height);

        if (!chapter_rect.intersects(visible_rect))
        {
            continue;
        }

        for (int para_idx = 0; para_idx < chapter.paragraphs.size(); ++para_idx)
        {
            const auto& para = chapter.paragraphs[para_idx];
            qreal para_top_y = chapter_top_y + para.y;
            QRectF para_rect(0, para_top_y, viewport()->width(), para.height);

            if (!para_rect.intersects(visible_rect))
            {
                continue;
            }

            QPointF draw_position(column_left_, para_top_y);
            painter.setPen(para.is_heading ? background_.heading : background_.text);
            QVector<QTextLayout::FormatRange> formatting;

            if (selection_visible)
            {
                text_position para_start_pos = {chapter.chapter_index, para_idx, 0};
                text_position para_end_pos = {chapter.chapter_index, para_idx, static_cast<int>(para.text_layout->text().length())};
                if (!(selection_end_pos < para_start_pos || selection_start_pos > para_end_pos))
                {
                    int start = (selection_start_pos > para_start_pos) ? selection_start_pos.char_index : 0;
                    int end = (selection_end_pos < para_end_pos) ? selection_end_pos.char_index : para_end_pos.char_index;
                    if (start < end)
                    {
                        QTextLayout::FormatRange selection_range;
                        selection_range.start = start;
                        selection_range.length = end - start;
                        selection_range.format.setBackground(background_.highlight);
                        selection_range.format.setForeground(background_.highlighted_text);
                        formatting.append(selection_range);
                    }
                }
            }

            append_search_formats(chapter.chapter_index, para, formatting);

            if (!formatting.isEmpty())
            {
                para.text_layout->draw(&painter, draw_position, formatting);
            }
            else
            {
                int line_count = para.text_layout->lineCount();
                if (line_count == 0)
                {
                    continue;
                }

                qreal para_start_y = draw_position.y();
                int first_visible_line = 0;
                int last_visible_line = line_count - 1;

                int low = 0;
                int high = line_count - 1;
                while (low <= high)
                {
                    int mid = (low + high) / 2;
                    const QTextLine& line = para.text_layout->lineAt(mid);
                    qreal line_bottom = para_start_y + line.y() + line.height();
                    if (line_bottom < visible_rect.top())
                    {
                        low = mid + 1;
                    }
                    else
                    {
                        high = mid - 1;
                    }
                }
                first_visible_line = low;

                low = 0;
                high = line_count - 1;
                while (low <= high)
                {
                    int mid = (low + high) / 2;
                    const QTextLine& line = para.text_layout->lineAt(mid);
                    qreal line_top = para_start_y + line.y();
                    if (line_top > visible_rect.bottom())
                    {
                        high = mid - 1;
                    }
                    else
                    {
                        low = mid + 1;
                    }
                }
                last_visible_line = high;

                for (int i = first_visible_line; i <= last_visible_line; ++i)
                {
                    if (i < 0 || i >= line_count)
                    {
                        continue;
                    }
                    const QTextLine& line = para.text_layout->lineAt(i);
                    line.draw(&painter, draw_position);
                }
            }
        }
    }
}

void novel_view::resizeEvent(QResizeEvent* event)
{
    QAbstractScrollArea::resizeEvent(event);
    relayout_and_redraw();
}

void novel_view::mousePressEvent(QMouseEvent* event)
{
    if (event->button() == Qt::LeftButton)
    {
        is_selecting_ = true;
        selection_start_ = map_point_to_text_position(event->pos());
        selection_end_ = selection_start_;
        viewport()->update();
    }
    QAbstractScrollArea::mousePressEvent(event);
}

void novel_view::mouseMoveEvent(QMouseEvent* event)
{
    if (is_selecting_)
    {
        selection_end_ = map_point_to_text_position(event->pos());
        viewport()->update();
    }
    QAbstractScrollArea::mouseMoveEvent(event);
}

void novel_view::mouseReleaseEvent(QMouseEvent* event)
{
    if (event->button() == Qt::LeftButton)
    {
        is_selecting_ = false;
    }
    QAbstractScrollArea::mouseReleaseEvent(event);
}

void novel_view::contextMenuEvent(QContextMenuEvent* event)
{
    if (!chapter_layouts_.isEmpty())
    {
        emit context_menu_requested(event->globalPos(), line_at(verticalScrollBar()->value() + event->pos().y()));
    }
}

bool novel_view::has_selected_text() const { return !selected_text().isEmpty(); }

void novel_view::copy_selection()
{
    QString selected = selected_text();
    if (!selected.isEmpty())
    {
        QApplication::clipboard()->setText(selected);
    }
}

void novel_view::set_search_highlight(const QString& keyword, const ChapterPosition& current_match)
{
    search_keyword_ = keyword;
    current_match_ = current_match;
    viewport()->update();
}

void novel_view::append_search_formats(int chapter_index, const paragraph_layout& para, QVector<QTextLayout::FormatRange>& formatting) const
{
    if (search_keyword_.isEmpty())
    {
        return;
    }
    const QString text = para.text_layout->text();
    qsizetype from = para.indent_length;
    while ((from = text.indexOf(search_keyword_, from, Qt::CaseSensitive)) != -1)
    {
        const ChapterPosition match{chapter_index, para.source_offset + from - para.indent_length};
        QTextLayout::FormatRange range;
        range.start = static_cast<int>(from);
        range.length = static_cast<int>(search_keyword_.size());
        if (match == current_match_)
        {
            range.format.setBackground(background_.highlight);
            range.format.setForeground(background_.highlighted_text);
        }
        else
        {
            QColor tint = background_.highlight;
            tint.setAlphaF(kMatchTintOpacity);
            range.format.setBackground(tint);
        }
        formatting.append(range);
        from += search_keyword_.size();
    }
}

void novel_view::clear_search()
{
    search_keyword_.clear();
    current_match_ = {};
    viewport()->update();
}

void novel_view::layout_chapter(chapter_layout& chapter, const QString& content, bool has_heading)
{
    chapter.paragraphs.clear();

    qsizetype line_start = 0;
    while (line_start < content.size())
    {
        const qsizetype newline = content.indexOf('\n', line_start);
        const qsizetype line_end = newline == -1 ? content.size() : newline;
        const QStringView line = QStringView(content).mid(line_start, line_end - line_start);
        const auto text_start = std::find_if(line.begin(), line.end(), [](QChar c) { return !c.isSpace(); });
        if (text_start != line.end())
        {
            paragraph_layout para;
            const QString text = line.trimmed().toString();
            para.is_heading = has_heading && chapter.paragraphs.isEmpty() && text.size() <= kMaxHeadingLength;
            para.indent_length = para.is_heading ? 0 : static_cast<int>(kIndent.size());
            para.text_layout = std::make_shared<QTextLayout>(para.is_heading ? text : kIndent + text);
            para.source_offset = line_start + std::distance(line.begin(), text_start);
            QTextOption option;
            option.setWrapMode(QTextOption::WrapAtWordBoundaryOrAnywhere);
            para.text_layout->setTextOption(option);
            chapter.paragraphs.append(std::move(para));
        }
        line_start = line_end + 1;
    }
    layout_paragraphs(chapter);
}

void novel_view::layout_paragraphs(chapter_layout& chapter) const
{
    const QFont& font = style_.font;
    const qreal paragraph_spacing = font.pointSizeF();

    chapter.height = chapter.paragraphs.isEmpty() ? 0 : QFontMetricsF(font).height();
    for (auto& para : chapter.paragraphs)
    {
        para.text_layout->setFont(font);
        para.text_layout->beginLayout();
        para.height = 0;
        while (true)
        {
            QTextLine line = para.text_layout->createLine();
            if (!line.isValid())
            {
                break;
            }
            line.setLineWidth(column_width_);
            line.setPosition(QPointF(0, para.height));
            para.height += line.height() * style_.line_spacing;
        }
        para.text_layout->endLayout();
        para.y = chapter.height;
        chapter.height += para.height + paragraph_spacing;
    }
}

void novel_view::relayout_all_chapters()
{
    // 换行会随字体和宽度变化，以视口顶部那一行的文字为锚点保持阅读位置。
    const ChapterPosition anchor = reading_position();
    const int offset_in_line = verticalScrollBar()->value() - qCeil(line_top(anchor));

    update_column();
    total_height_ = 0;
    for (auto& chapter_layout : chapter_layouts_)
    {
        layout_paragraphs(chapter_layout);
        chapter_layout.y = total_height_;
        total_height_ += chapter_layout.height;
    }

    update_scrollbar();
    if (anchor.is_valid())
    {
        verticalScrollBar()->setValue(qCeil(line_top(anchor)) + offset_in_line);
    }
}

void novel_view::update_scrollbar()
{
    int max_scroll = qMax(0, qRound(total_height_ - viewport()->height()));
    verticalScrollBar()->setPageStep(viewport()->height());
    verticalScrollBar()->setRange(0, max_scroll);
}

bool novel_view::needs_next_chapter() const
{
    return !chapter_layouts_.isEmpty() && verticalScrollBar()->value() > verticalScrollBar()->maximum() - (viewport()->height() / 2);
}

void novel_view::scroll_by_lines(int lines) { scroll_by(qRound(lines * QFontMetricsF(style_.font).height() * style_.line_spacing)); }

void novel_view::scroll_by_pages(qreal pages) { scroll_by(qRound(pages * viewport()->height())); }

void novel_view::scroll_by(int distance)
{
    const int target = verticalScrollBar()->value() + distance;
    verticalScrollBar()->setValue(target);
    if (target < 0 && first_displayed_chapter_index() > 0)
    {
        // 上一章还没加载，剩下的距离等它加载后再滚
        pending_scroll_up_ = -target;
        emit need_previous_chapter();
    }
}

void novel_view::on_scroll_value_changed(int value)
{
    viewport()->update();
    if (value > 0)
    {
        pending_scroll_up_ = 0;
    }

    if (!chapter_layouts_.isEmpty() && value < viewport()->height() / 2)
    {
        emit need_previous_chapter();
    }
    if (needs_next_chapter())
    {
        emit need_next_chapter();
    }
}

text_position novel_view::map_point_to_text_position(const QPoint& point) const    // NOLINT
{
    if (chapter_layouts_.isEmpty())
    {
        return {};
    }

    int scroll_y = verticalScrollBar()->value();
    QPointF doc_point(point.x(), point.y() + scroll_y);

    if (doc_point.y() < chapter_layouts_.first().y)
    {
        return {chapter_layouts_.first().chapter_index, 0, 0};
    }
    if (doc_point.y() >= total_height_)
    {
        const auto& last_chap = chapter_layouts_.last();
        if (last_chap.paragraphs.isEmpty())
        {
            return {last_chap.chapter_index, 0, 0};
        }
        int last_para_idx = static_cast<int>(last_chap.paragraphs.size()) - 1;
        const auto& last_para = last_chap.paragraphs.last();
        return {last_chap.chapter_index, last_para_idx, static_cast<int>(last_para.text_layout->text().length())};
    }

    int target_chap_idx = -1;
    for (int i = 0; i < chapter_layouts_.size(); ++i)
    {
        const auto& chapter = chapter_layouts_[i];
        if (doc_point.y() >= chapter.y && doc_point.y() < chapter.y + chapter.height)
        {
            target_chap_idx = i;
            break;
        }
    }

    if (target_chap_idx == -1)
    {
        return {};
    }

    const auto& chapter = chapter_layouts_[target_chap_idx];
    if (chapter.paragraphs.isEmpty())
    {
        return {chapter.chapter_index, 0, 0};
    }

    int target_para_idx = -1;
    for (int i = 0; i < chapter.paragraphs.size(); ++i)
    {
        if (chapter.y + chapter.paragraphs[i].y <= doc_point.y())
        {
            target_para_idx = i;
        }
        else
        {
            break;
        }
    }

    if (target_para_idx == -1)
    {
        target_para_idx = 0;
    }

    const auto& para = chapter.paragraphs[target_para_idx];
    qreal para_top_y = chapter.y + para.y;

    if (doc_point.y() >= para_top_y + para.height)
    {
        return {chapter.chapter_index, target_para_idx, static_cast<int>(para.text_layout->text().length())};
    }

    QPointF para_point = doc_point - QPointF(column_left_, para_top_y);

    int line_index = -1;
    for (int i = 0; i < para.text_layout->lineCount(); ++i)
    {
        if (para.text_layout->lineAt(i).rect().contains(para_point))
        {
            line_index = i;
            break;
        }
    }
    if (line_index == -1)
    {
        line_index = para.text_layout->lineForTextPosition(0).lineNumber();
        for (int i = 0; i < para.text_layout->lineCount(); ++i)
        {
            if (para.text_layout->lineAt(i).rect().top() <= para_point.y())
            {
                line_index = i;
            }
            else
            {
                break;
            }
        }
    }

    QTextLine line = para.text_layout->lineAt(line_index);
    int char_index = line.xToCursor(para_point.x());
    return {chapter.chapter_index, target_para_idx, char_index};
}

bool novel_view::has_selection() const
{
    return selection_is_valid(selection_start_) && selection_is_valid(selection_end_) && selection_start_ != selection_end_;
}

QString novel_view::selected_text() const
{
    if (!has_selection())
    {
        return {};
    }

    text_position start_pos = std::min(selection_start_, selection_end_);
    text_position end_pos = std::max(selection_start_, selection_end_);

    QStringList result_parts;

    for (const auto& chapter : chapter_layouts_)
    {
        const int chap_idx = chapter.chapter_index;
        if (chap_idx < start_pos.chapter_index || chap_idx > end_pos.chapter_index || chapter.paragraphs.isEmpty())
        {
            continue;
        }

        int para_start = (chap_idx == start_pos.chapter_index) ? start_pos.paragraph_index : 0;
        int para_end = (chap_idx == end_pos.chapter_index) ? end_pos.paragraph_index : static_cast<int>(chapter.paragraphs.size()) - 1;

        for (int para_idx = para_start; para_idx <= para_end; ++para_idx)
        {
            const auto& para = chapter.paragraphs[para_idx];
            const QString& para_text = para.text_layout->text();

            int selection_start_index = 0;
            if (chap_idx == start_pos.chapter_index && para_idx == start_pos.paragraph_index)
            {
                selection_start_index = start_pos.char_index;
            }

            int selection_end_index = static_cast<int>(para_text.length());
            if (chap_idx == end_pos.chapter_index && para_idx == end_pos.paragraph_index)
            {
                selection_end_index = end_pos.char_index;
            }

            int length = selection_end_index - selection_start_index;
            if (length > 0)
            {
                result_parts.append(para_text.mid(selection_start_index, length));
            }
        }
    }

    return result_parts.join('\n');
}

void novel_view::clear_selection()
{
    selection_start_ = {};
    selection_end_ = {};
    is_selecting_ = false;
}
