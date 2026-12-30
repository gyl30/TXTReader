#ifndef TXTREADER_NOVEL_MANAGER_H
#define TXTREADER_NOVEL_MANAGER_H

#include <atomic>
#include <optional>

#include <QList>
#include <QObject>
#include <QString>

#include "src/encoding/text_loader.h"
#include "search_offsets.h"
#include "book_document.h"
#include "src/parser/legacy_progress.h"

struct saved_progress
{
    qsizetype text_offset = 0;
    std::optional<txtreader::parser::LegacyProgress> legacy;    // 有值时需要换算成 text_offset
};

struct novel_load_result
{
    QString error;    // 非空表示打开失败
    document_ptr document;
    qsizetype start_offset = 0;
};

// 运行在工作线程。请求编号原样带回，调用方据此丢弃过期的回复。
class novel_manager : public QObject
{
    Q_OBJECT

   public:
    explicit novel_manager(QObject* parent = nullptr);
    ~novel_manager() override;

    void load_file(quint64 request_id, const QString& file_path, const QString& chapter_regex, const saved_progress& progress,
                   const std::atomic_bool& cancelled = false);
    void search(quint64 request_id, const QString& keyword);

   signals:
    void file_loaded(quint64 request_id, const novel_load_result& result);
    void search_results_ready(quint64 request_id, const QString& keyword, const search_offsets& offsets, bool complete);

   private:
    struct search_task
    {
        quint64 request_id;
        QString keyword;
        qsizetype next_offset = 0;
        search_offsets offsets;
        QList<int> borders;       // 仅长词使用：各前缀的最长相同首尾长度
        qsizetype matched = 0;    // 长词从 next_offset 起已核对相同的字数，可跨轮次延续

        void find_matches(QStringView text, qsizetype end);
        void follow_long_match(QStringView text, qsizetype end);
    };

    void start_search();
    void search_chunk(search_task task);

    QString pending_keyword_;
    quint64 search_request_id_ = 0;
    QString file_path_;
    qint64 file_size_ = -1;    // 上次成功打开前的大小，只用来判断是否值得提前解析
    QString chapter_regex_;
    document_ptr document_;
    std::unique_ptr<txtreader::encoding::text_hasher> hasher_;
};

#endif    // TXTREADER_NOVEL_MANAGER_H
