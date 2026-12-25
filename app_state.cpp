#include "app_state.h"

app_state::app_state(QObject* parent) : QObject(parent) {}

const QString& app_state::file_path() const { return file_path_; }

const QString& app_state::content_id() const { return content_id_; }

const QList<txtreader::parser::ChapterInfo>& app_state::chapters() const { return chapters_; }

int app_state::total_chapters() const { return static_cast<int>(chapters_.size()); }

qsizetype app_state::text_length() const { return text_length_; }

qsizetype app_state::to_text_offset(const txtreader::parser::ChapterPosition& position) const
{
    return chapters_[position.chapter_index].offset + position.offset;
}

int app_state::current_chapter_index() const { return current_chapter_index_; }

const QString& app_state::search_keyword() const { return search_keyword_; }

const QList<txtreader::parser::ChapterPosition>& app_state::search_results() const { return search_results_; }

int app_state::current_search_result_index() const { return current_search_result_index_; }

int app_state::total_search_results() const { return static_cast<int>(search_results_.size()); }

void app_state::clear()
{
    file_path_.clear();
    content_id_.clear();
    chapters_.clear();
    text_length_ = 0;
    current_chapter_index_ = -1;
    clear_search_results();
    emit cleared();
}

void app_state::set_file_path(const QString& file_path) { file_path_ = file_path; }

void app_state::set_content_id(const QString& content_id) { content_id_ = content_id; }

void app_state::set_chapters(const QList<txtreader::parser::ChapterInfo>& chapters, qsizetype text_length)
{
    chapters_ = chapters;
    text_length_ = text_length;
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

void app_state::set_search_results(const QString& keyword, const QList<txtreader::parser::ChapterPosition>& results)
{
    search_keyword_ = keyword;
    search_results_ = results;
    current_search_result_index_ = -1;
    emit search_results_changed();
}

void app_state::clear_search_results()
{
    search_keyword_.clear();
    search_results_.clear();
    current_search_result_index_ = -1;
    emit search_results_changed();
}

void app_state::set_current_search_result_index(int index)
{
    if (current_search_result_index_ != index)
    {
        current_search_result_index_ = index;
        emit search_results_changed();
    }
}
