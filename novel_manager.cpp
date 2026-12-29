#include "novel_manager.h"

#include <algorithm>
#include <future>

#include <QCryptographicHash>

#include "log.h"
#include "src/encoding/text_loader.h"
#include "src/parser/chapter_parser.h"

novel_manager::novel_manager(QObject* parent) : QObject(parent) {}

novel_manager::~novel_manager() { LOG_INFO("novel_manager destroyed"); }

static QString compute_content_id(const QString& text)
{
    const auto bytes = QByteArray::fromRawData(reinterpret_cast<const char*>(text.constData()), text.size() * qsizetype{sizeof(QChar)});
    return QString::fromLatin1(QCryptographicHash::hash(bytes, QCryptographicHash::Sha1).toHex());
}

void novel_manager::load_file(quint64 request_id, const QString& file_path, const QString& chapter_regex, const saved_progress& progress)
{
    auto loaded = txtreader::encoding::load_text_file(file_path);
    text_ = std::move(loaded.text);
    chapters_.clear();

    novel_load_result result;
    if (!loaded.error.isEmpty())
    {
        LOG_ERROR("open {} failed: {}", file_path.toStdString(), loaded.error.toStdString());
        result.error = loaded.error;
        emit file_loaded(request_id, result);
        return;
    }

    auto content_id = std::async(compute_content_id, text_);
    chapters_ = txtreader::parser::parse_chapters(text_, chapter_regex);
    LOG_INFO("loaded {} encoding {} chapters {}", file_path.toStdString(), loaded.encoding, chapters_.size());

    result.chapters = chapters_;
    result.text = text_;
    result.start_offset =
        progress.legacy ? txtreader::parser::legacy_progress_offset(text_, loaded.encoding, *progress.legacy) : progress.text_offset;
    result.start_offset = std::clamp<qsizetype>(result.start_offset, 0, text_.size());
    result.content_id = content_id.get();
    emit file_loaded(request_id, result);
}

void novel_manager::fetch_chapter(quint64 request_id, int chapter_index)
{
    if (chapter_index < 0 || chapter_index >= chapters_.size())
    {
        return;
    }
    const qsizetype start = chapters_[chapter_index].offset;
    const qsizetype end = chapter_index + 1 < chapters_.size() ? chapters_[chapter_index + 1].offset : text_.size();
    emit chapter_ready(request_id, chapter_index, text_.mid(start, end - start));
}

void novel_manager::search(quint64 request_id, const QString& keyword)
{
    QList<txtreader::parser::ChapterPosition> matches;
    if (!keyword.isEmpty())
    {
        qsizetype pos = 0;
        while ((pos = text_.indexOf(keyword, pos, Qt::CaseSensitive)) != -1)
        {
            matches.append(txtreader::parser::locate(chapters_, pos));
            pos += keyword.size();
        }
    }
    emit search_finished(request_id, keyword, matches);
}
