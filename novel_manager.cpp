#include "novel_manager.h"

#include <algorithm>
#include <chrono>
#include <functional>
#include <future>
#include <memory>
#include <utility>

#if defined(__SSE2__) || defined(_M_X64)
#include <emmintrin.h>
#endif

#include <QFileInfo>
#include <QtAlgorithms>
#include <QtEndian>

#include "log.h"
#include "src/encoding/text_loader.h"
#include "src/parser/chapter_parser.h"

using txtreader::encoding::text_change;
using txtreader::encoding::text_hasher;

novel_manager::novel_manager(QObject* parent) : QObject(parent) {}

novel_manager::~novel_manager() { LOG_INFO("novel_manager destroyed"); }

void novel_manager::load_file(quint64 request_id, const QString& file_path, const QString& chapter_regex, const saved_progress& progress,
                              const std::atomic_bool& cancelled)
{
    if (cancelled)
    {
        return;
    }
    search_request_id_ = request_id;
    pending_keyword_.clear();
    QString previous_id;
    QString prior_text;
    QList<txtreader::parser::ChapterInfo> chapters;
    if (document_ && file_path == file_path_)
    {
        previous_id = document_->content_id;
        prior_text = document_->text;
        if (chapter_regex == chapter_regex_)
        {
            chapters = document_->chapters;
        }
    }
    document_.reset();
    auto hasher = std::move(hasher_);

    // 大文件只改了规则时，核对文件的同时按新规则解析旧正文，文件有变就作废。大小已变的不必尝试，大小相同的仍要逐字核对。
    constexpr qsizetype min_parallel_size = 1024 * 1024;
    const qint64 file_size = QFileInfo(file_path).size();
    std::atomic_bool stale = false;
    std::future<QList<txtreader::parser::ChapterInfo>> reparsed;
    if (chapter_regex != chapter_regex_ && prior_text.size() >= min_parallel_size && file_size == file_size_)
    {
        reparsed = std::async(txtreader::parser::parse_chapters, prior_text, chapter_regex, std::cref(stale));
    }
    auto loaded = txtreader::encoding::load_text_file(file_path, cancelled, std::move(prior_text), true);
    stale = cancelled || loaded.change != text_change::unchanged;
    if (reparsed.valid())
    {
        auto status = std::future_status::timeout;
        while ((status = reparsed.wait_for(std::chrono::milliseconds(10))) == std::future_status::timeout)
        {
            stale = stale || cancelled;
        }
        if (status == std::future_status::ready)    // 线程不足时任务没有启动，由下面直接解析
        {
            chapters = reparsed.get();
        }
    }
    if (stale)
    {
        chapters.clear();
    }
    if (cancelled)
    {
        return;
    }
    auto& text = loaded.text;

    novel_load_result result;
    if (!loaded.error.isEmpty())
    {
        LOG_ERROR("open {} failed: {}", file_path.toStdString(), loaded.error.toStdString());
        result.error = loaded.error;
        emit file_loaded(request_id, result);
        return;
    }

    std::future<QString> content_id;
    if (loaded.change != text_change::unchanged)
    {
        if (loaded.change == text_change::replaced)
        {
            hasher = std::move(loaded.hasher);
        }
        if (!hasher)
        {
            hasher = std::make_unique<text_hasher>();
        }
        content_id = std::async([&hasher, &text, &cancelled] { return QString::fromLatin1(hasher->finish(text, cancelled).toHex()); });
    }
    if (chapters.isEmpty())
    {
        const auto parse = loaded.encoding == "UTF-8" ? txtreader::parser::index_decoded_text : txtreader::parser::parse_chapters;
        chapters = parse(text, chapter_regex, cancelled);
    }
    if (cancelled)
    {
        return;
    }
    LOG_INFO("loaded {} encoding {} chapters {}", file_path.toStdString(), loaded.encoding, chapters.size());

    result.start_offset =
        progress.legacy ? txtreader::parser::legacy_progress_offset(text, loaded.encoding, *progress.legacy) : progress.text_offset;
    result.start_offset = std::clamp<qsizetype>(result.start_offset, 0, text.size());
    auto id = content_id.valid() ? content_id.get() : previous_id;
    if (cancelled)
    {
        return;
    }
    hasher_ = std::move(hasher);
    file_path_ = file_path;
    file_size_ = file_size;
    chapter_regex_ = chapter_regex;
    document_ = std::make_shared<const book_document>(book_document{std::move(text), std::move(chapters), std::move(id)});
    result.document = document_;
    emit file_loaded(request_id, result);
}

// 列出关键字每个前缀的最长相同首尾长度，核对失败时据此续接，不必回头重读正文（KMP）。
static QList<int> prefix_borders(QStringView keyword)
{
    QList<int> borders(keyword.size(), 0);
    int matched = 0;
    for (qsizetype i = 1; i < keyword.size(); ++i)
    {
        while (matched > 0 && keyword[i] != keyword[matched])
        {
            matched = borders[matched - 1];
        }
        matched += keyword[i] == keyword[matched] ? 1 : 0;
        borders[i] = matched;
    }
    return borders;
}

static constexpr qsizetype kSearchBlockSize = 64;

static quint64 candidate_mask(const char16_t* heads, const char16_t* tails, int count, char16_t head, char16_t tail)
{
    quint64 candidates = 0;
#if defined(__SSE2__) || defined(_M_X64)
    if (count == kSearchBlockSize)
    {
        const auto match = [&](int i)
        {
            const auto first = _mm_cmpeq_epi16(_mm_loadu_si128(reinterpret_cast<const __m128i*>(heads + i)), _mm_set1_epi16(head));
            if (heads == tails)
            {
                return first;
            }
            const auto last = _mm_cmpeq_epi16(_mm_loadu_si128(reinterpret_cast<const __m128i*>(tails + i)), _mm_set1_epi16(tail));
            return _mm_and_si128(first, last);
        };
        for (int i = 0; i < kSearchBlockSize; i += 16)
        {
            const auto mask = _mm_packs_epi16(match(i), match(i + 8));
            candidates |= quint64(_mm_movemask_epi8(mask)) << i;
        }
        return candidates;
    }
#endif
    quint8 equal[kSearchBlockSize] = {};
    for (int i = 0; i < count; ++i)
    {
        equal[i] = (heads[i] == head) & (tails[i] == tail);
    }
    for (int i = 0; i < kSearchBlockSize; i += 8)
    {
        candidates |= (qFromLittleEndian<quint64>(equal + i) * Q_UINT64_C(0x0102040810204080) >> 56) << i;
    }
    return candidates;
}

// 搜索“人人”时，每串连续候选只保留第 1、3、5…位。给偶数位起始的串加一，
// 进位会清空整串，奇数位起始的串不变。与偶数位掩码异或后得到各串要保留的奇偶位。
static quint64 non_overlapping_pairs(quint64 candidates)
{
    constexpr quint64 even = 0x5555555555555555ULL;
    const quint64 starts = candidates & ~(candidates << 1);
    const quint64 carried = candidates + (starts & even);
    return candidates & (carried ^ even);
}

// 从 next_offset + matched 继续核对长词，直到命中、没有可延续的部分，或读到 end。
void novel_manager::search_task::follow_long_match(QStringView text, qsizetype end)
{
    const QStringView word(keyword);
    const int* const border = borders.constData();
    qsizetype length = matched;
    qsizetype position = next_offset + length;
    end = std::min(end, text.size());
    while (position < end)
    {
        const QChar current = text[position++];
        while (length > 0 && word[length] != current)
        {
            length = border[length - 1];
        }
        length += word[length] == current ? 1 : 0;
        if (length == word.size())
        {
            offsets.append(static_cast<int>(position - length));
            length = 0;
        }
        if (length == 0)
        {
            break;
        }
    }
    matched = length;
    next_offset = position - length;
}

// 从 next_offset 起查找不重叠命中，处理到 end 为止；短词核对到 end 之前的所有起点，长词核对到一半时留待下轮继续。
// 逐个调用 indexOf 在高频词上开销很大，这里每 64 字一段比较首尾两字，得到候选位图后再核对中间部分。
void novel_manager::search_task::find_matches(QStringView text, qsizetype end)
{
    if (matched > 0)
    {
        follow_long_match(text, end);
        if (matched > 0)
        {
            return;
        }
    }

    const QStringView word(keyword);
    const bool long_word = !borders.isEmpty();
    const qsizetype last = word.size() - 1;
    const char16_t head = word.front().unicode();
    const char16_t tail = word.back().unicode();
    const qsizetype scan_end = std::min(end, text.size() - last);
    for (qsizetype begin = next_offset; begin < scan_end;
         begin = long_word ? std::max(begin + kSearchBlockSize, next_offset) : begin + kSearchBlockSize)
    {
        const char16_t* const heads = text.utf16() + begin;
        const char16_t* const tails = heads + last;
        const int count = static_cast<int>(std::min(kSearchBlockSize, scan_end - begin));
        auto candidates = candidate_mask(heads, tails, count, head, tail);
        if (!candidates)
        {
            continue;
        }
        // 单字和首尾不同的双字词不会自重叠，候选位图就是完整命中。
        if (last == 0 || (last == 1 && head != tail))
        {
            offsets.append_mask(static_cast<int>(begin), candidates);
            continue;
        }
        if (last == 1)
        {
            // 上一段末位的命中已经占用了本段首字。
            if (begin < next_offset)
            {
                candidates &= ~quint64(1);
            }
            const auto pairs = non_overlapping_pairs(candidates);
            offsets.append_mask(static_cast<int>(begin), pairs);
            if (pairs >> (kSearchBlockSize - 1))
            {
                next_offset = begin + kSearchBlockSize + 1;
            }
            continue;
        }
        quint64 matches = 0;
        for (; candidates != 0; candidates &= candidates - 1)
        {
            const qsizetype match = begin + qCountTrailingZeroBits(candidates);
            if (match < next_offset)
            {
                continue;
            }
            if (long_word)
            {
                next_offset = match;
                follow_long_match(text, end);
                if (matched > 0)
                {
                    return;
                }
            }
            else if (text.mid(match + 1, last - 1) == word.mid(1, last - 1))
            {
                matches |= quint64(1) << (match - begin);
                next_offset = match + word.size();
            }
        }
        if (matches)
        {
            offsets.append_mask(static_cast<int>(begin), matches);
        }
    }
    next_offset = std::max(scan_end, next_offset);
}

void novel_manager::search(quint64 request_id, const QString& keyword)
{
    search_request_id_ = request_id;
    const bool scheduled = !pending_keyword_.isEmpty();
    pending_keyword_ = document_ ? keyword : QString();
    if (!scheduled && !pending_keyword_.isEmpty())
    {
        QMetaObject::invokeMethod(this, &novel_manager::start_search, Qt::QueuedConnection);
    }
}

void novel_manager::start_search()
{
    // 同一轮事件中的连续输入只为最后一个词建表和扫描。
    if (pending_keyword_.isEmpty())
    {
        return;
    }
    const QString keyword = std::exchange(pending_keyword_, QString());
    constexpr qsizetype max_short_size = 64;
    const bool long_word = keyword.size() > max_short_size && keyword.size() <= document_->text.size();
    search_chunk({search_request_id_, keyword, 0, {}, long_word ? prefix_borders(keyword) : QList<int>{}});
}

void novel_manager::search_chunk(search_task task)
{
    if (task.request_id != search_request_id_)
    {
        return;
    }

    // 每轮只处理一段正文，跨段的短词额外读到末尾，长词留下已核对的长度，避免漏掉命中。
    constexpr qsizetype chunk_size = 128 * 1024;
    const bool first_batch = task.offsets.isEmpty();
    task.find_matches(document_->text, task.next_offset + task.matched + chunk_size);

    // 只发布首批和完整结果；轮次之间让工作线程处理换书和取消。
    const bool complete = task.next_offset + task.keyword.size() > document_->text.size();
    if (complete || (first_batch && !task.offsets.isEmpty()))
    {
        emit search_results_ready(task.request_id, task.keyword, task.offsets, complete);
    }
    if (!complete)
    {
        QMetaObject::invokeMethod(this, [this, task = std::move(task)]() mutable { search_chunk(std::move(task)); }, Qt::QueuedConnection);
    }
}
