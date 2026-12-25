#ifndef TXTREADER_APP_STATE_H
#define TXTREADER_APP_STATE_H

#include <QList>
#include <QObject>
#include <QString>

#include "src/parser/chapter_info.h"

class app_state : public QObject
{
    Q_OBJECT

   public:
    explicit app_state(QObject* parent = nullptr);

    const QString& file_path() const;
    const QString& content_id() const;
    const QList<txtreader::parser::ChapterInfo>& chapters() const;
    int total_chapters() const;
    const QString& text() const;
    qsizetype text_length() const;
    qsizetype to_text_offset(const txtreader::parser::ChapterPosition& position) const;
    int current_chapter_index() const;
    const QList<qsizetype>& bookmarks() const;    // 文本偏移，从小到大
    int find_bookmark(const txtreader::parser::TextLine& line) const;    // 这一行里的书签，没有时返回 -1

    const QString& search_keyword() const;
    const QList<txtreader::parser::ChapterPosition>& search_results() const;
    int current_search_result_index() const;
    int total_search_results() const;

   public slots:
    void clear();
    void set_file_path(const QString& file_path);
    void set_content_id(const QString& content_id);
    void set_chapters(const QList<txtreader::parser::ChapterInfo>& chapters, const QString& text);
    void set_current_chapter_index(int index);
    void set_bookmarks(const QList<qsizetype>& bookmarks);

    void set_search_results(const QString& keyword, const QList<txtreader::parser::ChapterPosition>& results);
    void clear_search_results();
    void set_current_search_result_index(int index);

   signals:
    void cleared();
    void chapters_loaded();
    void current_chapter_index_changed(int index);
    void bookmarks_changed();
    void search_results_changed();
    void current_search_result_changed(int index);

   private:
    QString file_path_;
    QString content_id_;
    QList<txtreader::parser::ChapterInfo> chapters_;
    QString text_;    // 与 novel_manager 共享同一份数据，只读
    int current_chapter_index_ = -1;
    QList<qsizetype> bookmarks_;

    QString search_keyword_;
    QList<txtreader::parser::ChapterPosition> search_results_;
    int current_search_result_index_ = -1;
};

#endif    // TXTREADER_APP_STATE_H
