#ifndef TXTREADER_NOVEL_MANAGER_H
#define TXTREADER_NOVEL_MANAGER_H

#include <optional>

#include <QList>
#include <QObject>
#include <QString>

#include "src/parser/chapter_info.h"
#include "src/parser/legacy_progress.h"

struct saved_progress
{
    qsizetype text_offset = 0;
    std::optional<txtreader::parser::LegacyProgress> legacy;    // 有值时需要换算成 text_offset
};

struct novel_load_result
{
    QString error;    // 非空表示打开失败
    QList<txtreader::parser::ChapterInfo> chapters;
    QString content_id;    // 由正文算出，与文件名、位置、编码和换行格式无关
    qsizetype text_length = 0;
    qsizetype start_offset = 0;
};

// 运行在工作线程。请求编号原样带回，调用方据此丢弃过期的回复。
class novel_manager : public QObject
{
    Q_OBJECT

   public:
    explicit novel_manager(QObject* parent = nullptr);
    ~novel_manager() override;

    void load_file(quint64 request_id, const QString& file_path, const QString& chapter_regex, const saved_progress& progress);
    void fetch_chapter(quint64 request_id, int chapter_index);
    void search(quint64 request_id, const QString& keyword);

   signals:
    void file_loaded(quint64 request_id, const novel_load_result& result);
    void chapter_ready(quint64 request_id, int chapter_index, const QString& content);
    void search_finished(quint64 request_id, const QString& keyword, const QList<txtreader::parser::ChapterPosition>& matches);

   private:
    QString text_;
    QList<txtreader::parser::ChapterInfo> chapters_;
};

#endif    // TXTREADER_NOVEL_MANAGER_H
