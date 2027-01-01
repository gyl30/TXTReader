#include <QFontInfo>
#include <QPainter>
#include <QScrollBar>
#include <algorithm>
#include <cmath>
#include <utility>
#include <QtMath>
#include "novel_view.h"

using txtreader::parser::ChapterPosition;
using txtreader::parser::TextLine;

// 离视口超过这么多屏的章节会被释放，滚动回来时重新加载。
static constexpr int kRetainedViewports = 5;

static constexpr qreal kMinimumMargin = 32.0;
static constexpr float kMatchTintOpacity = 0.28F;

static inline bool selection_is_valid(const text_position& pos) { return pos.chapter_index != -1; }
static inline bool operator==(const text_position& lhs, const text_position& rhs)
{
    return lhs.chapter_index == rhs.chapter_index && lhs.paragraph_offset == rhs.paragraph_offset && lhs.char_index == rhs.char_index;
}
static inline bool operator!=(const text_position& lhs, const text_position& rhs) { return !(lhs == rhs); }
static inline bool operator<(const text_position& lhs, const text_position& rhs)
{
    if (lhs.chapter_index != rhs.chapter_index)
    {
        return lhs.chapter_index < rhs.chapter_index;
    }
    if (lhs.paragraph_offset != rhs.paragraph_offset)
    {
        return lhs.paragraph_offset < rhs.paragraph_offset;
    }
    return lhs.char_index < rhs.char_index;
}

static inline bool operator>(const text_position& lhs, const text_position& rhs) { return rhs < lhs; }

novel_view::novel_view(QWidget* parent) : QAbstractScrollArea(parent)
{
    viewport()->setAttribute(Qt::WA_OpaquePaintEvent);
    verticalScrollBar()->setSingleStep(20);
    connect(verticalScrollBar(), &QScrollBar::valueChanged, this, &novel_view::on_scroll_value_changed);
    setVerticalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
}

void novel_view::set_reading_style(const reading_style& style)
{
    style_ = style;
    // 字体对话框返回的样式名（如 Bold）会优先于字重，排版时只覆盖副本。
    style_.font.setStyleName({});
    style_.font.setWeight(QFont::Light);
    style_.font.setLetterSpacing(QFont::AbsoluteSpacing, style.letter_spacing);
    update_column();
    relayout_and_redraw();
}

void novel_view::set_background(const reading_background& background)
{
    if (background_.color == background.color && background_.text == background.text && background_.heading == background.heading &&
        background_.highlight == background.highlight && background_.highlighted_text == background.highlighted_text)
    {
        return;
    }
    if (background_.text != background.text || background_.heading != background.heading || !search_keyword_.isEmpty())
    {
        line_cache_.clear();
    }
    background_ = background;
    viewport()->update();
}

void novel_view::update_column()
{
    if (style_.max_chars_per_line <= 0)
    {
        column_left_ = 0;
        column_width_ = qMax(1, viewport()->width());
        return;
    }
    const qreal available = qMax(1.0, viewport()->width() - (2 * kMinimumMargin));
    const qreal char_width = QFontMetricsF(style_.font).horizontalAdvance("国");
    // 取整数个字宽，否则不足一个字的余量会全部留在右侧，看起来偏左
    const int chars_per_line = qBound(1, qFloor(available / char_width), style_.max_chars_per_line);
    column_width_ = qCeil(char_width * chars_per_line);
    column_left_ = qFloor((viewport()->width() - column_width_) / 2);
}

void novel_view::clear_content()
{
    reflow_anchor_ = {};
    line_cache_.clear();
    layout_.clear();
    pending_scroll_up_ = 0;
    clear_selection();
    update_scrollbar(0);
    viewport()->update();
}

void novel_view::prepend_chapter_content(int chapter_index, const txtreader::parser::ChapterText& content, bool has_heading)
{
    const auto first = first_displayed_chapter_index();
    const qreal top = scroll_top();
    const int pending = std::exchange(pending_scroll_up_, 0);
    layout_.insert_chapter(chapter_index, content, has_heading, true);
    // 先实测交界处，再从原章节开头扣除尚未滚完的距离。
    const qreal boundary = layout_.top_for_position({first, 0}, std::max(pending, viewport()->height()));
    update_scrollbar(boundary + top - pending);
    if (!has_selection())
    {
        layout_.trim_after(scroll_top() + (kRetainedViewports + 1) * viewport()->height());
        update_scrollbar(scroll_top());
    }
    viewport()->update();
}

void novel_view::append_chapter_content(int chapter_index, const txtreader::parser::ChapterText& content, bool has_heading)
{
    layout_.insert_chapter(chapter_index, content, has_heading, false);
    const qreal top = scroll_top();
    const qreal old_height = layout_.height();
    if (!has_selection())
    {
        layout_.trim_before(top - kRetainedViewports * viewport()->height());
    }
    update_scrollbar(top + layout_.height() - old_height);
    viewport()->update();
}

void novel_view::relayout_and_redraw()
{
    int offset = 0;
    const ChapterPosition anchor = reading_position(&offset);
    line_cache_.clear();
    layout_.set_style(style_, column_width_);
    update_scrollbar(std::ceil(layout_.top_for_position(anchor, viewport()->height())) + offset);
    // 新行首可能比原位置更靠前，连续调整宽度时始终从同一处排版。
    reflow_anchor_ = {anchor, offset};
    refresh_viewport();
}

void novel_view::refresh_viewport()
{
    selection_end_row_ = {};
    viewport()->update();
    if (needs_next_chapter())
    {
        emit need_next_chapter();
    }
}

bool novel_view::is_chapter_displayed(int chapter_index) const
{
    const auto& blocks = layout_.blocks();
    const auto it =
        std::lower_bound(blocks.begin(), blocks.end(), chapter_index, [](const auto& block, int index) { return block.chapter_index < index; });
    return it != blocks.end() && it->chapter_index == chapter_index;
}

int novel_view::first_displayed_chapter_index() const { return layout_.blocks().isEmpty() ? -1 : layout_.blocks().first().chapter_index; }

int novel_view::last_displayed_chapter_index() const { return layout_.blocks().isEmpty() ? -1 : layout_.blocks().last().chapter_index; }

ChapterPosition novel_view::reading_position(int* line_inset) const
{
    if (!reflow_anchor_.position.is_valid())
    {
        return line_at(scroll_top(), line_inset).start;
    }
    if (line_inset)
    {
        *line_inset = reflow_anchor_.inset;
    }
    return reflow_anchor_.position;
}

TextLine novel_view::top_line() const { return line_at(scroll_top()); }

// 行间空白归上一行。
static QTextLine line_at_y(const QTextLayout& layout, qreal y)
{
    int first = 0;
    int end = layout.lineCount();
    while (first + 1 < end)
    {
        const int mid = (first + end) / 2;
        if (layout.lineAt(mid).y() <= y)
        {
            first = mid;
        }
        else
        {
            end = mid;
        }
    }
    return layout.lineAt(first);
}

TextLine novel_view::line_at(qreal y, int* line_inset) const
{
    if (line_inset)
    {
        *line_inset = 0;
    }
    if (layout_.blocks().isEmpty())
    {
        return {};
    }
    const auto block_index = layout_.index_at(y);
    const auto& block = layout_.blocks()[block_index];
    const auto block_y = layout_.block_top(block_index);
    if (!block.paragraph_count)
    {
        return {{block.chapter_index, 0}, 0};
    }
    const auto& para = *layout_.layout(block).at_y(y - block_y);
    const auto line = line_at_y(*para.text_layout, y - block_y - para.y);
    if (line_inset)
    {
        *line_inset = int(y - std::ceil(block_y + para.y + line.y()));
    }
    const int start = std::max(0, line.textStart() - para.indent_length);
    const int end = std::max(0, line.textStart() + line.textLength() - para.indent_length);
    return {{block.chapter_index, para.source_offset + start}, end - start};
}

bool novel_view::scroll_to(const ChapterPosition& position, qreal offset)
{
    reflow_anchor_ = {};
    const qreal target = layout_.top_for_position(position, viewport()->height(), offset);
    const bool reachable = std::ceil(target) <= std::max(0.0, std::round(layout_.height() - viewport()->height()));
    update_scrollbar(std::ceil(target));
    return reachable;
}

bool novel_view::scroll_to_top(const ChapterPosition& position, int line_inset)
{
    if (line_inset > 0)
    {
        const auto limit = QFontMetricsF(style_.font).height() * style_.line_spacing + style_.font.pointSizeF();
        if (line_inset < limit)
        {
            return scroll_to(position, -line_inset);
        }
    }
    return scroll_to(position, 0);
}

bool novel_view::scroll_to_center(const ChapterPosition& position) { return scroll_to(position, viewport()->height() / 2.0); }

void novel_view::paintEvent(QPaintEvent* event)
{
    QPainter painter(viewport());
    painter.setRenderHint(QPainter::TextAntialiasing);
    // 字形和高亮的边缘可能跨越不足一个像素的行界。
    painter.fillRect(event->rect(), background_.color);
    // 窗口边条会留下与视口等高的脏区。空白边距只需涂底色。
    const int margin = qMax(0, int(column_left_) / 2);
    const auto column = viewport()->rect().adjusted(margin, 0, -margin, 0);
    const QRegion damage = event->region().intersected(column);
    if (damage.isEmpty())
    {
        return;
    }
    const QRect visible_rect = damage.boundingRect().adjusted(0, -2, 0, 2);
    const qreal scroll_y = scroll_top();
    const qreal top = scroll_y + visible_rect.top();
    const qreal bottom = scroll_y + visible_rect.bottom();

    const text_position selection_start_pos = std::min(selection_start_, selection_end_);
    const text_position selection_end_pos = std::max(selection_start_, selection_end_);
    const bool selection_visible = has_selection();
    const auto scale = viewport()->devicePixelRatioF();
    // 非整数缩放下，逐像素滚动会反复光栅化整屏大字。
    const bool cache_lines = line_cache_.fits(viewport()->size(), scale) && QFontInfo(style_.font).pixelSize() * scale > 64;
    // 选区和空白字符的高亮可能超出行末字形。
    const bool bounded = !selection_visible && (cache_lines || damage.rectCount() > 1) &&
                         std::none_of(search_keyword_.cbegin(), search_keyword_.cend(), [](QChar ch) { return ch.isSpace(); });
    const bool clip_to_text = damage.rectCount() > 1 && bounded;
    const bool cache_matches = cache_lines && bounded && !search_keyword_.isEmpty() &&
                               line_cache_.fits_highlights(viewport()->size(), scale, style_.line_spacing);
    const auto& blocks = layout_.blocks();
    for (auto index = layout_.index_at(top); index < blocks.size(); ++index)
    {
        const auto block_y = layout_.block_top(index);
        if (block_y > bottom)
        {
            break;
        }
        const auto& block = blocks[index];
        if (!block.paragraph_count)
        {
            continue;
        }
        const auto& data = layout_.layout(block);
        QRect clip = visible_rect;
        // 先裁掉文字右侧的空白，否则缩放边条会把新露出一行的重绘范围扩到整屏。
        if (clip_to_text)
        {
            const int right = qCeil(column_left_ + data.text_right) + 2;
            clip = damage.intersected(QRect(0, 0, right, viewport()->height())).boundingRect().adjusted(0, -2, 0, 2);
        }
        const qreal clip_top = scroll_y + clip.top();
        const qreal clip_bottom = scroll_y + clip.bottom();
        if (clip.isEmpty() || block_y + data.height < clip_top)
        {
            continue;
        }
        const auto first = data.at_y(clip_top - block_y);
        for (auto it = first; it != data.paragraphs.end() && block_y + it->y <= clip_bottom; ++it)
        {
            const auto& para = *it;
            const qreal y = block_y + para.y;
            const auto first_line = line_at_y(*para.text_layout, clip_top - y);
            const auto last_line = line_at_y(*para.text_layout, clip_bottom - y);
            const text_range visible{first_line.textStart(), last_line.textStart() + last_line.textLength()};
            QPointF draw_position(column_left_, y - scroll_y);
            painter.setPen(para.is_heading ? background_.heading : background_.text);
            QVector<QTextLayout::FormatRange> formatting;
            append_search_formats(block, para, visible, formatting);

            if (selection_visible)    // 选区放在最后，盖住搜索高亮，否则重叠处的文字看不清
            {
                text_position para_start_pos = {block.chapter_index, para.source_offset, 0};
                text_position para_end_pos = {block.chapter_index, para.source_offset, static_cast<int>(para.text_layout->text().length())};
                if (!(selection_end_pos < para_start_pos || selection_start_pos > para_end_pos))
                {
                    const int start = std::max(visible.start, (selection_start_pos > para_start_pos) ? selection_start_pos.char_index : 0);
                    const int end =
                        std::min(visible.end, (selection_end_pos < para_end_pos) ? selection_end_pos.char_index : para_end_pos.char_index);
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

            if (cache_lines && (formatting.isEmpty() || cache_matches))
            {
                for (int n = first_line.lineNumber(); n <= last_line.lineNumber(); ++n)
                {
                    line_cache_.draw(painter, block.chapter_index, para, n, draw_position, formatting, background_.color);
                }
            }
            else
            {
                para.text_layout->draw(&painter, draw_position, formatting, clip);
            }
        }
    }
}

void novel_view::resizeEvent(QResizeEvent* event)
{
    QAbstractScrollArea::resizeEvent(event);
    const auto previous_width = column_width_;
    update_column();
    if (column_width_ != previous_width)
    {
        relayout_and_redraw();
        return;
    }
    update_scrollbar(scroll_top());
    refresh_viewport();
}

void novel_view::mousePressEvent(QMouseEvent* event)
{
    if (event->button() == Qt::LeftButton)
    {
        is_selecting_ = true;
        selection_start_ = map_point_to_text_position(event->pos(), selection_end_row_);
        selection_end_ = selection_start_;
        viewport()->update();
    }
    QAbstractScrollArea::mousePressEvent(event);
}

void novel_view::mouseMoveEvent(QMouseEvent* event)
{
    if (is_selecting_)
    {
        QRect row;
        const auto next = map_point_to_text_position(event->pos(), row);
        if (next != selection_end_)
        {
            selection_end_ = next;
            if (selection_end_row_.isValid() && row.isValid())
            {
                viewport()->update(selection_end_row_.united(row));
            }
            else
            {
                viewport()->update();
            }
        }
        selection_end_row_ = row;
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
    if (!layout_.blocks().isEmpty())
    {
        emit context_menu_requested(event->globalPos(), line_at(scroll_top() + event->pos().y()));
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
    line_cache_.clear();
    search_keyword_ = keyword;
    current_match_ = current_match;
    viewport()->update();
}

// 只标出可见的匹配：排版引擎处理大量格式很慢，一段几万字时会卡住界面。
void novel_view::append_search_formats(const reading_block& block,
                                       const paragraph_layout& para,
                                       const text_range& visible,
                                       QVector<QTextLayout::FormatRange>& formatting) const
{
    if (search_keyword_.isEmpty())
    {
        return;
    }
    // 在原文中多看一个关键词的长度，跨分块的命中在两边分别着色。
    const qsizetype start = para.source_offset;
    const qsizetype end = start + para.text_layout->text().size() - para.indent_length;
    const qsizetype context = search_keyword_.size() - 1;
    const auto visible_start = start + visible.start - para.indent_length;
    const auto visible_end = start + visible.end - para.indent_length;
    auto begin = block.continuation && start == block.start ? std::max<qsizetype>(0, start - context) : start;
    // 关键词首字不重复时，各次命中不会重叠，可以从可见行前直接开始匹配。
    if (visible_start - context > begin && !QStringView(search_keyword_).sliced(1).contains(search_keyword_.front()))
    {
        begin = visible_start - context;
    }
    const auto limit = block.continues ? visible_end + context : std::min(end, visible_end + context);
    const auto text = block.content.view().mid(begin, limit - begin);
    const auto add_match = [&](qsizetype offset, bool current)
    {
        const auto first = std::max(start, offset) - start + para.indent_length;
        const auto last = std::min(end, offset + search_keyword_.size()) - start + para.indent_length;
        if (first >= visible.end || last <= visible.start)
        {
            return;
        }
        QTextLayout::FormatRange range;
        range.start = int(first);
        range.length = int(last - first);
        if (current)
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
    };
    qsizetype from = 0;
    while ((from = text.indexOf(search_keyword_, from)) != -1)
    {
        add_match(begin + from, false);
        from += search_keyword_.size();
    }
    // 重复字符在分块开头可能按不同位置配对，当前命中始终以全书搜索的偏移为准。
    if (current_match_.chapter_index == block.chapter_index && current_match_.offset < end && current_match_.offset + search_keyword_.size() > start)
    {
        add_match(current_match_.offset, true);
    }
}

void novel_view::clear_search()
{
    if (search_keyword_.isEmpty())
    {
        return;
    }
    set_search_highlight({}, {});
}

qreal novel_view::scroll_top() const { return scroll_origin_ + verticalScrollBar()->value(); }

void novel_view::update_scrollbar(qreal top)
{
    const int height = viewport()->height();
    top = std::clamp(top, 0.0, std::max(0.0, layout_.height() - height));
    const auto target = std::round(layout_.prepare_viewport(top, height));
    const qreal limit = std::max(0.0, std::round(layout_.height() - height));

    // QScrollBar 只支持 int。超高文档沿用像素步长，靠近范围两端时平移原点。
    constexpr int span = 1 << 30;
    const int maximum = int(std::min<qreal>(span, limit));
    if (target - scroll_origin_ < span / 4 || target - scroll_origin_ > span * 0.75 || scroll_origin_ > limit - maximum)
    {
        const auto origin = std::clamp(target - span / 2, 0.0, limit - maximum);
        if (origin != scroll_origin_)
        {
            scroll_origin_ = origin;
            viewport()->update();
        }
    }
    auto* bar = verticalScrollBar();
    const int value = int(std::clamp(target - scroll_origin_, 0.0, qreal(maximum)));
    bar->setPageStep(height);
    // 收缩范围前先移入新范围，避免 Qt 临时跳到页尾并触发加载。
    if (bar->value() > maximum)
    {
        bar->setValue(value);
    }
    bar->setRange(0, maximum);
    bar->setValue(value);
}

// 视口中没有被窗口直属控件（如无边框窗口的缩放边条）盖住的部分。
static QRegion uncovered_region(const QWidget* viewport)
{
    const QWidget* window = viewport->window();
    const QPoint origin = viewport->mapTo(window, QPoint());
    QRegion region(viewport->rect());
    for (const QObject* child : window->children())
    {
        const auto* widget = qobject_cast<const QWidget*>(child);
        if (widget != nullptr && !widget->isWindow() && widget->isVisible() && !widget->isAncestorOf(viewport))
        {
            region -= widget->geometry().translated(-origin);
        }
    }
    return region;
}

void novel_view::scrollContentsBy(int dx, int dy)
{
    selection_end_row_ = {};
    // 只要有一点重叠，Qt 就会放弃移动已有像素而重绘整个区域，所以被盖住的窄条单独重绘。
    const QRegion uncovered = uncovered_region(viewport());
    if (uncovered.rectCount() != 1)
    {
        viewport()->scroll(dx, dy);
        return;
    }
    QRect moved = uncovered.boundingRect();
    viewport()->scroll(dx, dy, moved);
    const auto bounds = viewport()->rect();
    if (moved == bounds)
    {
        return;
    }
    // 分数缩放时，滚动和重绘可能把交界处舍入到不同的物理像素。
    const auto scale = viewport()->devicePixelRatioF();
    if (scale != qRound(scale))
    {
        if (moved.left() > bounds.left())
        {
            moved.adjust(1, 0, 0, 0);
        }
        if (moved.right() < bounds.right())
        {
            moved.adjust(0, 0, -1, 0);
        }
    }
    viewport()->update(QRegion(bounds) - moved);
}

bool novel_view::needs_next_chapter() const { return !layout_.blocks().isEmpty() && scroll_top() > layout_.height() - viewport()->height() * 1.5; }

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
    reflow_anchor_ = {};
    update_scrollbar(scroll_top());
    if (verticalScrollBar()->value() != value)
    {
        viewport()->update();
        return;
    }
    if (value > 0)
    {
        pending_scroll_up_ = 0;
    }

    if (!layout_.blocks().isEmpty() && value < viewport()->height() / 2)
    {
        emit need_previous_chapter();
    }
    if (needs_next_chapter())
    {
        emit need_next_chapter();
    }
}

text_position novel_view::map_point_to_text_position(const QPoint& point, QRect& row) const
{
    if (layout_.blocks().isEmpty())
    {
        return {};
    }
    row = {};
    const qreal y = point.y() + scroll_top();
    if (y < 0)
    {
        return {first_displayed_chapter_index(), layout_.blocks().first().start, 0};
    }
    const auto block_index = layout_.index_at(y);
    const auto& block = layout_.blocks()[block_index];
    const auto block_y = layout_.block_top(block_index);
    if (!block.paragraph_count)
    {
        return {block.chapter_index, 0, 0};
    }
    const auto& para = *layout_.layout(block).at_y(y - block_y);
    const auto line = line_at_y(*para.text_layout, y - block_y - para.y);
    const qreal line_y = block_y + para.y + line.y() - scroll_top();
    row = QRectF(0, line_y, viewport()->width(), line.height()).toAlignedRect().adjusted(0, -2, 0, 2);
    const int index = y >= block_y + para.y + line.y() + line.height() * style_.line_spacing && line.lineNumber() == para.text_layout->lineCount() - 1
                          ? int(para.text_layout->text().size())
                          : line.xToCursor(point.x() - column_left_);
    return {block.chapter_index, para.source_offset, index};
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

    QString result;
    for (const auto& block : layout_.blocks())
    {
        if (block.chapter_index < start_pos.chapter_index || block.chapter_index > end_pos.chapter_index ||
            (block.chapter_index == start_pos.chapter_index && block.end <= start_pos.paragraph_offset) ||
            (block.chapter_index == end_pos.chapter_index && block.start > end_pos.paragraph_offset))
        {
            continue;
        }
        for (const auto& para : block.texts())
        {
            const auto& text = para.text;
            const text_position first{block.chapter_index, para.source_offset, 0};
            const text_position last{block.chapter_index, para.source_offset, int(text.size())};
            if (last < start_pos || end_pos < first)
            {
                continue;
            }
            const int start = std::max(first, start_pos).char_index;
            const int end = std::min(last, end_pos).char_index;
            if (start < end)
            {
                if (!result.isEmpty() && para.indent_length)
                {
                    result.append('\n');
                }
                result.append(QStringView(text).mid(start, end - start));
            }
        }
    }
    return result;
}

void novel_view::clear_selection()
{
    selection_start_ = {};
    selection_end_ = {};
    is_selecting_ = false;
}
