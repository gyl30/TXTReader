#ifndef TXTREADER_CHAPTER_INFO_H
#define TXTREADER_CHAPTER_INFO_H

#include <QList>
#include <QString>

namespace txtreader
{
namespace parser
{

// 所有偏移都是解码后文本中的字符偏移。
struct ChapterInfo
{
    QString title;
    qsizetype offset = 0;
    bool has_heading = true;    // 章节内容的第一行是标题；补出来的"[前言]""[全文]"没有
};

class ChapterText
{
   public:
    ChapterText(const QString& book = {}, qsizetype start = 0, qsizetype length = -1) : book_(book), start_(start), length_(length) {}

    static ChapterText from_book(const QString& book, const QList<ChapterInfo>& chapters, int index)
    {
        const auto start = chapters[index].offset;
        const auto end = index + 1 < chapters.size() ? chapters[index + 1].offset : book.size();
        return {book, start, end - start};
    }

    [[nodiscard]] QStringView view() const { return QStringView(book_).mid(start_, length_); }

   private:
    QString book_;
    qsizetype start_;
    qsizetype length_;
};

struct ChapterPosition
{
    int chapter_index = -1;
    qsizetype offset = 0;    // 相对章节开头

    [[nodiscard]] bool is_valid() const { return chapter_index >= 0; }
};

inline bool operator==(const ChapterPosition& lhs, const ChapterPosition& rhs)
{
    return lhs.chapter_index == rhs.chapter_index && lhs.offset == rhs.offset;
}

// 排版后的一行文字。
struct TextLine
{
    ChapterPosition start;
    qsizetype length = 0;
};

ChapterPosition locate(const QList<ChapterInfo>& chapters, qsizetype text_offset);

}    // namespace parser
}    // namespace txtreader

#endif    // TXTREADER_CHAPTER_INFO_H
