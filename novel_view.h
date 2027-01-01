#ifndef TXTREADER_NOVEL_VIEW_H
#define TXTREADER_NOVEL_VIEW_H

#include <QAbstractScrollArea>
#include <QApplication>
#include <QClipboard>
#include <QFont>
#include <QMouseEvent>
#include "src/ui/reading_layout.h"
#include "src/ui/reading_line_cache.h"
#include "src/parser/chapter_info.h"
#include "src/ui/reading_background.h"
#include "src/ui/reading_style.h"

struct text_position
{
    int chapter_index = -1;
    qsizetype paragraph_offset = -1;
    int char_index = -1;
};

struct text_range
{
    int start = 0;
    int end = 0;
};

class novel_view : public QAbstractScrollArea
{
    Q_OBJECT

   public:
    explicit novel_view(QWidget* parent = nullptr);

    void set_reading_style(const reading_style& style);
    void set_background(const reading_background& background);
    void clear_content();
    void prepend_chapter_content(int chapter_index, const txtreader::parser::ChapterText& content, bool has_heading);
    void append_chapter_content(int chapter_index, const txtreader::parser::ChapterText& content, bool has_heading);

    [[nodiscard]] bool is_chapter_displayed(int chapter_index) const;
    [[nodiscard]] int first_displayed_chapter_index() const;
    [[nodiscard]] int last_displayed_chapter_index() const;
    [[nodiscard]] txtreader::parser::ChapterPosition reading_position(int* line_inset = nullptr) const;    // 重排期间保留原来的阅读位置
    [[nodiscard]] txtreader::parser::TextLine top_line() const;
    [[nodiscard]] bool needs_next_chapter() const;
    [[nodiscard]] bool has_selected_text() const;

    // 目标章节必须已显示。内容不足以滚动到位时返回 false，加载后续章节后可重试。
    bool scroll_to_top(const txtreader::parser::ChapterPosition& position, int line_inset = 0);
    bool scroll_to_center(const txtreader::parser::ChapterPosition& position);
    void scroll_by_lines(int lines);
    void scroll_by_pages(qreal pages);
    void set_search_highlight(const QString& keyword, const txtreader::parser::ChapterPosition& current_match);

   signals:
    void need_previous_chapter();
    void need_next_chapter();
    void context_menu_requested(const QPoint& global_position, const txtreader::parser::TextLine& line);

   public slots:
    void copy_selection();
    void clear_search();

   protected:
    void paintEvent(QPaintEvent* event) override;
    void scrollContentsBy(int dx, int dy) override;
    void resizeEvent(QResizeEvent* event) override;
    void mousePressEvent(QMouseEvent* event) override;
    void mouseMoveEvent(QMouseEvent* event) override;
    void mouseReleaseEvent(QMouseEvent* event) override;
    void contextMenuEvent(QContextMenuEvent* event) override;

   private:
    void update_column();
    void relayout_and_redraw();
    void refresh_viewport();
    [[nodiscard]] txtreader::parser::TextLine line_at(qreal y, int* line_inset = nullptr) const;
    bool scroll_to(const txtreader::parser::ChapterPosition& position, qreal offset);
    void scroll_by(int distance);
    [[nodiscard]] bool has_selection() const;
    void append_search_formats(const reading_block& block,
                               const paragraph_layout& para,
                               const text_range& visible,
                               QVector<QTextLayout::FormatRange>& formatting) const;
    [[nodiscard]] qreal scroll_top() const;
    void update_scrollbar(qreal top);
    [[nodiscard]] text_position map_point_to_text_position(const QPoint& point, QRect& row) const;
    [[nodiscard]] QString selected_text() const;
    void clear_selection();

   private slots:
    void on_scroll_value_changed(int value);

   private:
    struct reading_anchor
    {
        txtreader::parser::ChapterPosition position;
        int inset = 0;
    };

    reading_anchor reflow_anchor_;
    reading_layout layout_;
    reading_line_cache line_cache_;
    qreal scroll_origin_ = 0;
    int pending_scroll_up_ = 0;

    reading_style style_;
    reading_background background_ = reading_backgrounds().first();
    qreal column_left_ = 0.0;
    qreal column_width_ = 0.0;

    bool is_selecting_ = false;
    text_position selection_start_;
    text_position selection_end_;
    QRect selection_end_row_;

    QString search_keyword_;
    txtreader::parser::ChapterPosition current_match_;
};

#endif    // TXTREADER_NOVEL_VIEW_H
