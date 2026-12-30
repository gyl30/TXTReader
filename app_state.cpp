#include "app_state.h"

#include <algorithm>

app_state::app_state(QObject* parent) : QObject(parent) {}

const QString& app_state::file_path() const { return file_path_; }

const QString& app_state::content_id() const { return document_->content_id; }

const QList<txtreader::parser::ChapterInfo>& app_state::chapters() const { return document_->chapters; }

int app_state::total_chapters() const { return static_cast<int>(document_->chapters.size()); }

const QString& app_state::text() const { return document_->text; }

qsizetype app_state::text_length() const { return document_->text.size(); }

const QList<qsizetype>& app_state::bookmarks() const { return bookmarks_; }

qsizetype app_state::to_text_offset(const txtreader::parser::ChapterPosition& position) const
{
    return document_->chapters[position.chapter_index].offset + position.offset;
}

int app_state::current_chapter_index() const { return current_chapter_index_; }

const QString& app_state::search_keyword() const { return search_keyword_; }

txtreader::parser::ChapterPosition app_state::search_result(int row) const { return txtreader::parser::locate(document_->chapters, search_offsets_[row]); }

int app_state::current_search_result_index() const { return current_search_result_index_; }

int app_state::total_search_results() const { return search_offsets_.size(); }

// 调整字号后会重新折行，书签不一定还在行首。
int app_state::find_bookmark(const txtreader::parser::TextLine& line) const
{
    const qsizetype first = to_text_offset(line.start);
    const auto bookmark = std::lower_bound(bookmarks_.begin(), bookmarks_.end(), first);
    const bool found = bookmark != bookmarks_.end() && *bookmark < first + std::max<qsizetype>(line.length, 1);
    return found ? static_cast<int>(std::distance(bookmarks_.begin(), bookmark)) : -1;
}

void app_state::clear()
{
    file_path_.clear();
    document_ = std::make_shared<const book_document>();
    current_chapter_index_ = -1;
    set_bookmarks({});
    clear_search_results();
    emit cleared();
}

void app_state::set_file_path(const QString& file_path) { file_path_ = file_path; }

txtreader::parser::ChapterText app_state::chapter(int index) const { return document_->chapter(index); }

void app_state::set_document(document_ptr document)
{
    document_ = std::move(document);
    emit chapters_loaded();
}

void app_state::set_current_chapter_index(int index)
{
    if (current_chapter_index_ != index)
    {
        current_chapter_index_ = index;
        emit current_chapter_index_changed(index);
    }
}

void app_state::set_bookmarks(const QList<qsizetype>& bookmarks)
{
    bookmarks_ = bookmarks;
    emit bookmarks_changed();
}

void app_state::set_search_results(const QString& keyword, const search_offsets& offsets, bool extended)
{
    if (extended && offsets.size() == search_offsets_.size())
    {
        return;
    }
    search_keyword_ = keyword;
    search_offsets_ = offsets;
    if (!extended)
    {
        current_search_result_index_ = -1;
    }
    emit search_results_changed(extended);
}

void app_state::clear_search_results() { set_search_results({}, {}, false); }

void app_state::set_current_search_result_index(int index)
{
    if (current_search_result_index_ != index)
    {
        current_search_result_index_ = index;
        emit current_search_result_changed(index);
    }
}
