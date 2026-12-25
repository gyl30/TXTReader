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
    qsizetype text_length() const;
    qsizetype to_text_offset(const txtreader::parser::ChapterPosition& position) const;
    int current_chapter_index() const;

    const QString& search_keyword() const;
    const QList<txtreader::parser::ChapterPosition>& search_results() const;
    int current_search_result_index() const;
    int total_search_results() const;

   public slots:
    void clear();
    void set_file_path(const QString& file_path);
    void set_content_id(const QString& content_id);
    void set_chapters(const QList<txtreader::parser::ChapterInfo>& chapters, qsizetype text_length);
    void set_current_chapter_index(int index);

    void set_search_results(const QString& keyword, const QList<txtreader::parser::ChapterPosition>& results);
    void clear_search_results();
    void set_current_search_result_index(int index);

   signals:
    void cleared();
    void chapters_loaded();
    void current_chapter_index_changed(int index);
    void search_results_changed();

   private:
    QString file_path_;
    QString content_id_;
    QList<txtreader::parser::ChapterInfo> chapters_;
    qsizetype text_length_ = 0;
    int current_chapter_index_ = -1;

    QString search_keyword_;
    QList<txtreader::parser::ChapterPosition> search_results_;
    int current_search_result_index_ = -1;
};

#endif    // TXTREADER_APP_STATE_H
