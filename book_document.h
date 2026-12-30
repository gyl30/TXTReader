#ifndef TXTREADER_BOOK_DOCUMENT_H
#define TXTREADER_BOOK_DOCUMENT_H

#include <memory>

#include "src/parser/chapter_info.h"

struct book_document
{
    QString text;
    QList<txtreader::parser::ChapterInfo> chapters;
    QString content_id;

    [[nodiscard]] txtreader::parser::ChapterText chapter(int index) const
    {
        return txtreader::parser::ChapterText::from_book(text, chapters, index);
    }
};

using document_ptr = std::shared_ptr<const book_document>;

#endif    // TXTREADER_BOOK_DOCUMENT_H
