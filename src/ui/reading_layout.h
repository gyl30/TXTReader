#ifndef TXTREADER_READING_LAYOUT_H
#define TXTREADER_READING_LAYOUT_H

#include <QCache>
#include <QTextLayout>
#include <memory>
#include <vector>

#include "../parser/chapter_info.h"
#include "reading_style.h"

struct paragraph_text
{
    qsizetype source_offset;
    int indent_length;
    QString text;
};

struct paragraph_layout
{
    std::unique_ptr<QTextLayout> text_layout;
    qsizetype source_offset;
    int indent_length;
    bool is_heading;
    qreal y;
};

struct block_layout
{
    std::vector<paragraph_layout> paragraphs;
    qreal height = 0;
    qreal text_right = 0;

    [[nodiscard]] std::vector<paragraph_layout>::const_iterator at_y(qreal y) const;
    [[nodiscard]] const paragraph_layout& at_offset(qsizetype offset) const;
};

// 原文与分块索引保留到整章卸载。精排结果可以随时淘汰，实测高度仍有效。
struct reading_block
{
    int chapter_index;
    txtreader::parser::ChapterText content;
    qsizetype start = 0;
    qsizetype end = 0;
    int paragraph_count = 0;
    bool heading = false;
    bool continuation = false;
    bool continues = false;
    bool measured = false;
    qreal cumulative = 0;
    qreal height = 0;

    [[nodiscard]] QList<paragraph_text> texts() const;
};

// 某种排版下整章实测的分块高度，顺序与分块索引一致。
struct height_snapshot
{
    struct record
    {
        int chapter_index;
        qsizetype start;
        qreal height;
    };

    QFont font;
    qreal line_height;
    qreal line_spacing;
    qreal width;
    quint64 layout_id;
    std::vector<record> records;
};

class reading_layout
{
   public:
    void clear();
    void set_style(const reading_style& style, qreal width);
    void insert_chapter(int chapter_index, const txtreader::parser::ChapterText& content, bool has_heading, bool prepend);
    void trim_before(qreal top);
    void trim_after(qreal bottom);

    [[nodiscard]] const QList<reading_block>& blocks() const { return blocks_; }
    [[nodiscard]] qreal height() const;
    [[nodiscard]] qreal block_top(qsizetype index) const;
    [[nodiscard]] qsizetype index_at(qreal y) const;
    [[nodiscard]] const block_layout& layout(const reading_block& block) const;
    [[nodiscard]] qreal top_for_position(const txtreader::parser::ChapterPosition& position, int viewport_height, qreal viewport_offset = 0);
    [[nodiscard]] qreal prepare_viewport(qreal top, int height);

   private:
    qreal prepare_neighbors(qsizetype index, qreal offset, int height);
    void index_heights();
    void initialize_height(reading_block& block);
    bool measure(qsizetype index);
    void remember_heights();
    [[nodiscard]] std::vector<height_snapshot::record> take_heights();

    QList<reading_block> blocks_;
    using block_key = QPair<int, qsizetype>;
    mutable QCache<QPair<quint64, block_key>, block_layout> cache_{16};
    quint64 layout_id_ = 0;
    quint64 next_layout_id_ = 1;
    std::vector<height_snapshot> snapshots_;
    reading_style style_;
    QFont heading_font_;
    qreal width_ = 1;
    qreal line_height_ = 1;
    int chars_per_line_ = 1;
};

#endif    // TXTREADER_READING_LAYOUT_H
