#ifndef TXTREADER_NOVEL_VIEW_H
#define TXTREADER_NOVEL_VIEW_H

#include <QAbstractScrollArea>
#include <QApplication>
#include <QClipboard>
#include <QFont>
#include <QList>
#include <QMouseEvent>
#include <QTextLayout>
#include <memory>
#include "src/parser/chapter_info.h"
#include "src/ui/reading_background.h"
#include "src/ui/reading_style.h"

struct paragraph_layout
{
    std::shared_ptr<QTextLayout> text_layout;
    qsizetype source_offset = 0;    // 段落正文在章节内容中的偏移
    int indent_length = 0;          // 排版时加在段首的缩进字符数
    bool is_heading = false;
    qreal height = 0.0;
    qreal y = 0.0;
};

struct chapter_layout
{
    int chapter_index;
    QList<paragraph_layout> paragraphs;
    qreal height = 0.0;
    qreal y = 0.0;
};

struct text_position
{
    int chapter_index = -1;
    int paragraph_index = -1;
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
    void prepend_chapter_content(int chapter_index, const QString& content, bool has_heading);
    void append_chapter_content(int chapter_index, const QString& content, bool has_heading);
    void relayout_and_redraw();

    [[nodiscard]] bool is_chapter_displayed(int chapter_index) const;
    [[nodiscard]] int first_displayed_chapter_index() const;
    [[nodiscard]] int last_displayed_chapter_index() const;
    [[nodiscard]] txtreader::parser::ChapterPosition reading_position() const;    // 屏幕顶部那一行的开头
    [[nodiscard]] txtreader::parser::TextLine top_line() const;
    [[nodiscard]] bool needs_next_chapter() const;
    [[nodiscard]] bool has_selected_text() const;

    // 目标章节必须已显示。内容不足以滚动到位时返回 false，加载后续章节后可重试。
    bool scroll_to_top(const txtreader::parser::ChapterPosition& position);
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
    void resizeEvent(QResizeEvent* event) override;
    void mousePressEvent(QMouseEvent* event) override;
    void mouseMoveEvent(QMouseEvent* event) override;
    void mouseReleaseEvent(QMouseEvent* event) override;
    void contextMenuEvent(QContextMenuEvent* event) override;

   private:
    void layout_chapter(chapter_layout& chapter, const QString& content, bool has_heading);
    void update_column();
    void layout_paragraphs(chapter_layout& chapter) const;
    void relayout_all_chapters();
    void trim_leading_chapters();
    void trim_trailing_chapters();
    [[nodiscard]] const chapter_layout* find_chapter(int chapter_index) const;
    [[nodiscard]] txtreader::parser::TextLine line_at(qreal y) const;
    [[nodiscard]] qreal line_top(const txtreader::parser::ChapterPosition& position) const;
    bool scroll_to(qreal y);
    void scroll_by(int distance);
    [[nodiscard]] bool has_selection() const;
    void append_search_formats(int chapter_index,
                               const paragraph_layout& para,
                               const text_range& visible,
                               QVector<QTextLayout::FormatRange>& formatting) const;
    void update_scrollbar();
    [[nodiscard]] text_position map_point_to_text_position(const QPoint& point) const;
    [[nodiscard]] QString selected_text() const;
    void clear_selection();

   private slots:
    void on_scroll_value_changed(int value);

   private:
    QList<chapter_layout> chapter_layouts_;
    qreal total_height_ = 0.0;
    int pending_scroll_up_ = 0;

    reading_style style_;
    QFont heading_font_;
    reading_background background_ = reading_backgrounds().first();
    qreal column_left_ = 0.0;
    qreal column_width_ = 0.0;

    bool is_selecting_ = false;
    text_position selection_start_;
    text_position selection_end_;

    QString search_keyword_;
    txtreader::parser::ChapterPosition current_match_;
};

#endif    // TXTREADER_NOVEL_VIEW_H
