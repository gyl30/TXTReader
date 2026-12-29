#include "novel_manager.h"

#include <algorithm>
#include <chrono>
#include <functional>
#include <future>

#include <QCryptographicHash>
#include <QFileInfo>

#include "log.h"
#include "src/encoding/text_loader.h"
#include "src/parser/chapter_parser.h"

novel_manager::novel_manager(QObject* parent) : QObject(parent) {}

novel_manager::~novel_manager() { LOG_INFO("novel_manager destroyed"); }

static QString compute_content_id(const QString& text, const std::atomic_bool& cancelled)
{
    QCryptographicHash hash(QCryptographicHash::Sha1);
    constexpr qsizetype block_size = 1024 * 1024;
    for (qsizetype offset = 0; offset < text.size(); offset += block_size)
    {
        if (cancelled)
        {
            return {};
        }
        const qsizetype count = std::min(block_size, text.size() - offset);
        hash.addData(QByteArray::fromRawData(reinterpret_cast<const char*>(text.constData() + offset), count * qsizetype{sizeof(QChar)}));
    }
    return QString::fromLatin1(hash.result().toHex());
}

void novel_manager::load_file(quint64 request_id, const QString& file_path, const QString& chapter_regex, const saved_progress& progress,
                              const std::atomic_bool& cancelled)
{
    if (cancelled)
    {
        return;
    }
    search_request_id_ = request_id;
    if (file_path != file_path_)
    {
        text_.clear();
        chapters_.clear();
    }
    file_path_.clear();

    // 大文件只改了规则时，核对文件的同时按新规则解析旧正文，文件有变就作废。大小已变的不必尝试，大小相同的仍要逐字核对。
    constexpr qsizetype min_parallel_size = 1024 * 1024;
    const qint64 file_size = QFileInfo(file_path).size();
    std::atomic_bool stale = false;
    std::future<QList<txtreader::parser::ChapterInfo>> reparsed;
    if (chapter_regex != chapter_regex_)
    {
        chapters_.clear();
        if (text_.size() >= min_parallel_size && file_size == file_size_)
        {
            reparsed = std::async(txtreader::parser::parse_chapters, text_, chapter_regex, std::cref(stale));
        }
    }
    auto loaded = txtreader::encoding::load_text_file(file_path, cancelled, std::move(text_));
    stale = cancelled || !loaded.unchanged;
    if (reparsed.valid())
    {
        auto status = std::future_status::timeout;
        while ((status = reparsed.wait_for(std::chrono::milliseconds(10))) == std::future_status::timeout)
        {
            stale = stale || cancelled;
        }
        if (status == std::future_status::ready)    // 线程不足时任务没有启动，由下面直接解析
        {
            chapters_ = reparsed.get();
        }
    }
    if (stale)
    {
        chapters_.clear();
    }
    if (cancelled)
    {
        return;
    }
    text_ = std::move(loaded.text);

    novel_load_result result;
    if (!loaded.error.isEmpty())
    {
        LOG_ERROR("open {} failed: {}", file_path.toStdString(), loaded.error.toStdString());
        result.error = loaded.error;
        emit file_loaded(request_id, result);
        return;
    }

    std::future<QString> content_id;
    if (!loaded.unchanged)
    {
        content_id = std::async(compute_content_id, text_, std::cref(cancelled));
    }
    if (chapters_.isEmpty())
    {
        chapters_ = txtreader::parser::parse_chapters(text_, chapter_regex, cancelled);
    }
    if (cancelled)
    {
        return;
    }
    LOG_INFO("loaded {} encoding {} chapters {}", file_path.toStdString(), loaded.encoding, chapters_.size());

    result.chapters = chapters_;
    result.text = text_;
    result.start_offset =
        progress.legacy ? txtreader::parser::legacy_progress_offset(text_, loaded.encoding, *progress.legacy) : progress.text_offset;
    result.start_offset = std::clamp<qsizetype>(result.start_offset, 0, text_.size());
    if (content_id.valid())
    {
        content_id_ = content_id.get();
    }
    if (cancelled)
    {
        return;
    }
    file_path_ = file_path;
    file_size_ = file_size;
    chapter_regex_ = chapter_regex;
    result.content_id = content_id_;
    emit file_loaded(request_id, result);
}

void novel_manager::fetch_chapter(quint64 request_id, int chapter_index)
{
    if (file_path_.isEmpty() || chapter_index < 0 || chapter_index >= chapters_.size())
    {
        return;
    }
    emit chapter_ready(request_id, chapter_index, txtreader::parser::ChapterText::from_book(text_, chapters_, chapter_index));
}

void novel_manager::search(quint64 request_id, const QString& keyword)
{
    search_request_id_ = request_id;
    if (!keyword.isEmpty())
    {
        search_chunk({request_id, keyword, 0, {}});
    }
}

void novel_manager::search_chunk(search_task task)
{
    if (task.request_id != search_request_id_)
    {
        return;
    }

    // 每轮只处理一段可能的匹配起点，额外读到关键字末尾，避免漏掉跨段命中。
    constexpr qsizetype chunk_size = 128 * 1024;
    const QStringView keyword(task.keyword);
    const auto end = task.next_offset + chunk_size;
    const auto text = QStringView(text_).left(end + keyword.size() - 1);
    const bool first_batch = task.offsets.isEmpty();
    qsizetype match = 0;
    while ((match = text.indexOf(keyword, task.next_offset, Qt::CaseSensitive)) >= 0)
    {
        task.offsets.append(static_cast<int>(match));
        task.next_offset = match + keyword.size();
    }
    task.next_offset = std::max(end, task.next_offset);

    // 只发布首批和完整结果；轮次之间让工作线程处理章节加载、换书和取消。
    const bool complete = task.next_offset + keyword.size() > text_.size();
    if (complete || (first_batch && !task.offsets.isEmpty()))
    {
        emit search_results_ready(task.request_id, task.keyword, task.offsets, complete);
    }
    if (!complete)
    {
        QMetaObject::invokeMethod(this, [this, task = std::move(task)]() mutable { search_chunk(std::move(task)); }, Qt::QueuedConnection);
    }
}
