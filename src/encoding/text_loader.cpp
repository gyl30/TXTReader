#include "text_loader.h"

#include <algorithm>
#include <array>
#include <cerrno>
#include <cstring>
#include <exception>
#include <functional>
#include <optional>
#include <utility>

#ifdef TXTREADER_HAS_OPENSSL
#include <openssl/evp.h>
#endif

#include <QCryptographicHash>
#include <QFile>
#include <QFileInfo>
#include <QSemaphore>
#include <QStringDecoder>
#include <QThread>
#include <QThreadPool>
#include <QtEndian>
#include <boost/locale.hpp>
#include <iconv.h>

#include "../../log.h"
#include "encoding_detector.h"
#include "utf16.h"

namespace txtreader
{
namespace encoding
{

static constexpr const char* kUtf16Native = Q_BYTE_ORDER == Q_LITTLE_ENDIAN ? "UTF-16LE" : "UTF-16BE";

// UTF-16 和 UTF-32 要整个字符跳过，否则后面的文字会错位。
static size_t code_unit_size(const std::string& encoding)
{
    if (encoding.rfind("UTF-16", 0) == 0)
    {
        return 2;
    }
    return encoding.rfind("UTF-32", 0) == 0 ? 4 : 1;
}

// 逐块转换并跳过无法识别的字节，跨块的字符由调用方保留到下一块。
class iconv_decoder
{
   public:
    explicit iconv_decoder(const std::string& encoding)
        : converter_(iconv_open(kUtf16Native, encoding.c_str())), unit_size_(code_unit_size(encoding))
    {
    }
    ~iconv_decoder()
    {
        if (is_valid())
        {
            iconv_close(converter_);
        }
    }
    Q_DISABLE_COPY(iconv_decoder)

    // 编码不受支持时为 false。
    bool is_valid() const { return converter_ != reinterpret_cast<iconv_t>(-1); }

    // 追加到 text 末尾，返回已消费的字节数。
    qsizetype decode(QByteArrayView data, QString& text)
    {
        const size_t pending = std::min(static_cast<size_t>(data.size()), pending_skip_);
        pending_skip_ -= pending;
        char* input = const_cast<char*>(data.data()) + pending;    // iconv 的接口不带 const，但不会改写输入
        size_t input_left = static_cast<size_t>(data.size()) - pending;
        qsizetype written = text.size();
        text.resize(written + static_cast<qsizetype>(input_left) + 1);
        while (input_left > 0)
        {
            char* output = reinterpret_cast<char*>(text.data() + written);
            size_t output_left = static_cast<size_t>(text.size() - written) * sizeof(QChar);
            const size_t converted = iconv(converter_, &input, &input_left, &output, &output_left);
            const int error = errno;
            written = text.size() - static_cast<qsizetype>(output_left / sizeof(QChar));
            if (converted != static_cast<size_t>(-1))
            {
                break;
            }
            if (error == E2BIG)
            {
                text.resize(text.size() * 2);
            }
            else if (error == EILSEQ)    // glibc 对个别 UHC 字节会先消费完输入再报错，不足的部分从下一块跳过
            {
                const size_t skipped = std::min(input_left, unit_size_);
                input += skipped;
                input_left -= skipped;
                pending_skip_ = unit_size_ - skipped;
            }
            else
            {
                break;    // 输入已用完，或末尾是不完整的字符
            }
        }
        text.resize(written);
        return data.size() - static_cast<qsizetype>(input_left);
    }

   private:
    iconv_t converter_;
    size_t unit_size_;
    size_t pending_skip_ = 0;
};

static QString convert_to_unicode(const QByteArray& data, const std::string& encoding)
{
    if (encoding == "UTF-8")
    {
        return QString::fromUtf8(data);
    }
    if (iconv_decoder decoder(encoding); decoder.is_valid())
    {
        QString text;
        decoder.decode(data, text);
        return text;
    }
    // glibc 的 iconv 不支持 HZ-GB-2312 等少数编码，交给 Boost 的 ICU 后端。它慢两百倍，不能用作常规路径。
    try
    {
        return QString::fromStdString(boost::locale::conv::to_utf<char>(data.constData(), data.constData() + data.size(), encoding));
    }
    catch (const std::exception& e)
    {
        LOG_ERROR("decode with {} failed, fallback to UTF-8: {}", encoding, e.what());
        return QString::fromUtf8(data);
    }
}

// 就地统一 begin 之后的换行。after_cr 表示 begin 之前刚把一个 \r 换成了 \n，紧跟的 \n 属于同一个换行。
static void normalize_newlines(QString& text, qsizetype begin = 0, bool after_cr = false)
{
    const qsizetype size = text.size();
    const bool skip_first = after_cr && begin < size && text.at(begin) == u'\n';
    qsizetype cr = text.indexOf(u'\r', begin);
    if (!skip_first && cr < 0)
    {
        return;
    }

    QChar* chars = text.data();
    qsizetype read = begin + (skip_first ? 1 : 0);
    qsizetype written = begin;
    while (cr >= 0)
    {
        std::memmove(chars + written, chars + read, static_cast<size_t>(cr - read) * sizeof(QChar));
        written += cr - read;
        chars[written++] = u'\n';
        read = cr + 1;
        if (read < size && chars[read] == u'\n')
        {
            ++read;
        }
        cr = QStringView(chars, size).indexOf(u'\r', read);
    }
    std::memmove(chars + written, chars + read, static_cast<size_t>(size - read) * sizeof(QChar));
    text.truncate(written + size - read);
}

static LoadedText normalize_text(LoadedText result)
{
    if (result.text.startsWith(QChar(0xFEFF)))
    {
        result.text.remove(0, 1);
    }
    normalize_newlines(result.text);
    return result;
}

LoadedText decode_text(const QByteArray& data)
{
    auto detected = detect_encoding(data);
    if (detected.decoded.isNull())
    {
        detected.decoded = convert_to_unicode(data, detected.name);
    }
    return normalize_text({std::move(detected.decoded), std::move(detected.name), {}});
}

// 输入和解码结果都能留在二级缓存里。
static constexpr qsizetype kBlockSize = 512 * 1024;

// 每段启动一次后台任务，不能太小。
static constexpr qsizetype kHashBlockSize = 2 * 1024 * 1024;

// 正文从 offset 起的一段原始数据，不复制。
static QByteArray hash_block(const QString& text, qsizetype offset)
{
    const auto bytes = QByteArrayView(reinterpret_cast<const char*>(text.constData()), text.size() * qsizetype{sizeof(QChar)}).sliced(offset);
    return QByteArray::fromRawData(bytes.data(), std::min(kHashBlockSize, bytes.size()));
}

// 内容标识兼容已有阅读记录。只对快照取摘要，让原状态可继续处理追加章节。
class text_hasher::digest
{
   public:
    void add(const QByteArray& bytes)
    {
#ifdef TXTREADER_HAS_OPENSSL
        // 小书直接用 Qt，追加章节时沿用首次选定的实现。
        if (!started_)
        {
            started_ = true;
            if (bytes.size() == kHashBlockSize)
            {
                context_ = start();
            }
        }
        if (context_)
        {
            if (EVP_DigestUpdate(context_.get(), bytes.constData(), bytes.size()) != 1)
            {
                failed_ = true;
                context_.reset();
            }
            return;
        }
#endif
        qt_.addData(bytes);
    }

    QByteArray result() const
    {
#ifdef TXTREADER_HAS_OPENSSL
        if (failed_)
        {
            return {};
        }
        if (context_)
        {
            Context snapshot(EVP_MD_CTX_new(), EVP_MD_CTX_free);
            unsigned char bytes[EVP_MAX_MD_SIZE];
            unsigned int size = 0;
            if (snapshot && EVP_MD_CTX_copy_ex(snapshot.get(), context_.get()) == 1 && EVP_DigestFinal_ex(snapshot.get(), bytes, &size) == 1)
            {
                return QByteArray(reinterpret_cast<const char*>(bytes), size);
            }
            return {};
        }
#endif
        return qt_.result();
    }

    void restart_with_qt()
    {
#ifdef TXTREADER_HAS_OPENSSL
        context_.reset();
        failed_ = false;
#endif
        qt_.reset();
    }

   private:
#ifdef TXTREADER_HAS_OPENSSL
    using Context = std::unique_ptr<EVP_MD_CTX, decltype(&EVP_MD_CTX_free)>;
    static Context start()
    {
        Context ctx(EVP_MD_CTX_new(), EVP_MD_CTX_free);
        if (ctx && EVP_DigestInit_ex(ctx.get(), EVP_sha1(), nullptr) != 1)
        {
            ctx.reset();
        }
        return ctx;
    }
    Context context_{nullptr, EVP_MD_CTX_free};
    bool started_ = false;
    bool failed_ = false;
#endif
    QCryptographicHash qt_{QCryptographicHash::Sha1};
};

text_hasher::text_hasher() : hash_(std::make_unique<digest>()) {}
text_hasher::~text_hasher() = default;

// 每次解码只保留一块待计算的数据。退出解码循环时先等这一块完成，再交出或丢弃摘要。
class text_hasher::worker
{
   public:
    worker() { pool_.setMaxThreadCount(1); }

    void advance(text_hasher& hasher, const QString& text)
    {
        const QByteArray block = hash_block(text, hasher.hashed_bytes_);
        if (block.size() < kHashBlockSize || !ready_.tryAcquire())
        {
            return;
        }
        chunk_.resize(block.size());
        std::memcpy(chunk_.data(), block.constData(), static_cast<size_t>(block.size()));
        hasher.hashed_bytes_ += block.size();
        pool_.start([this, &hasher]()
        {
            hasher.hash_->add(chunk_);
            ready_.release();
        });
    }

   private:
    QByteArray chunk_;
    QSemaphore ready_{1};
    QThreadPool pool_;    // 最后声明，析构时先等任务结束
};

QByteArray text_hasher::finish(const QString& text, const std::atomic_bool& cancelled)
{
    const auto complete = [&]() -> QByteArray
    {
        for (QByteArray block = hash_block(text, hashed_bytes_); !block.isEmpty(); block = hash_block(text, hashed_bytes_))
        {
            if (cancelled)
            {
                return {};
            }
            hash_->add(block);
            hashed_bytes_ += block.size();
        }
        return hash_->result();
    };
    const auto id = complete();
    if (!id.isEmpty() || cancelled)
    {
        return id;
    }
    // 加速库中途失败时，丢弃部分状态并重新计算整个正文。
    hash_->restart_with_qt();
    hashed_bytes_ = 0;
    return complete();
}

static LoadedText not_plain_text() { return {{}, {}, QStringLiteral("请选择普通文本文件")}; }

// 逐块整理解码结果，与上次的正文一致时直接沿用，不另占一份内存。
class text_builder
{
   public:
    text_builder(QString previous, qsizetype capacity, bool with_hash)
        : previous_(std::move(previous)), capacity_(capacity), with_hash_(with_hash)
    {
    }

    // 开始解码，或改用其他编码重新解码。
    void restart()
    {
        matched_ = 0;
        change_ = text_change::replaced;
        committed_ = 0;
        after_cr_ = false;
        at_start_ = true;
        contains_null_ = false;
        text_.resize(0);
        hasher_.reset();
        if (previous_.isEmpty())
        {
            hasher_ = with_hash_ ? std::make_unique<text_hasher>() : nullptr;
            text_.reserve(capacity_);
        }
    }

    // 解码器把新的一块追加到这里，再调用 commit。
    QString& buffer() { return text_; }

    void commit(text_hasher::worker& worker, bool normalized)
    {
        if (text_.size() == committed_)
        {
            return;
        }
        if (at_start_ && text_.startsWith(QChar(0xFEFF)))
        {
            text_.remove(0, 1);
        }
        at_start_ = false;
        // 旧正文不含 \r 和空字符，与它相同的一块不必再整理和检查。
        if (!normalized && !after_cr_ && consume_matched())
        {
            return;
        }
        if (!normalized)
        {
            const bool ends_with_cr = text_.endsWith(u'\r');
            normalize_newlines(text_, committed_, after_cr_);
            after_cr_ = ends_with_cr;
            contains_null_ = contains_null_ || QStringView(text_).sliced(committed_).contains(QChar::Null);
        }
        if (previous_.isEmpty())
        {
            committed_ = text_.size();
            if (hasher_)
            {
                worker.advance(*hasher_, text_);
            }
            return;
        }
        if (consume_matched())
        {
            return;
        }
        if (QStringView(text_).startsWith(QStringView(previous_).sliced(matched_)))
        {
            change_ = text_change::appended;
        }
        QString merged;
        if (previous_.isDetached())
        {
            merged = std::move(previous_);
            merged.truncate(matched_);
        }
        else
        {
            merged.reserve(capacity_);
            merged.append(QStringView(previous_).first(matched_));
        }
        merged.append(text_);
        text_ = std::move(merged);
        previous_.clear();
        committed_ = text_.size();
        if (with_hash_ && change_ != text_change::appended)
        {
            hasher_ = std::make_unique<text_hasher>();
            worker.advance(*hasher_, text_);
        }
    }

    LoadedText finish(std::string encoding)
    {
        if (contains_null_)
        {
            return not_plain_text();
        }
        if (previous_.isEmpty())
        {
            return {std::move(text_), std::move(encoding), {}, change_, std::move(hasher_)};
        }
        const auto change = matched_ == previous_.size() ? text_change::unchanged : text_change::replaced;
        previous_.truncate(matched_);
        return {std::move(previous_), std::move(encoding), {}, change};
    }

   private:
    // 暂存区与旧正文的后续内容一致时，清空暂存区并前移。
    bool consume_matched()
    {
        if (previous_.isEmpty() || !QStringView(previous_).sliced(matched_).startsWith(text_))
        {
            return false;
        }
        matched_ += text_.size();
        text_.resize(0);
        return true;
    }

    QString previous_;    // 非空表示目前完全一致
    QString text_;
    std::unique_ptr<text_hasher> hasher_;    // 与旧正文比较时为空，通常不需要重算
    qsizetype capacity_;
    bool with_hash_;
    text_change change_ = text_change::replaced;
    qsizetype matched_ = 0;
    qsizetype committed_ = 0;    // text_ 中已整理的长度，正文一致时 text_ 只是暂存区
    bool after_cr_ = false;
    bool at_start_ = true;
    bool contains_null_ = false;
};

class utf8_decoder
{
   public:
    static constexpr qsizetype kInvalid = -1;

    explicit utf8_decoder(bool strict) : strict_(strict) {}

    // 第一个非 ASCII 字节在文件中的位置，没有时为负数。
    qsizetype first_non_ascii() const { return first_non_ascii_; }

    // 追加到 text 末尾，返回已消费的字节数。严格模式遇到非法输入返回 kInvalid。
    qsizetype decode(QByteArrayView data, bool last, QString& text)
    {
        const qsizetype bom_size = offset_ == 0 && data.startsWith("\xEF\xBB\xBF") ? 3 : 0;
        const auto complete = data.chopped(last ? 0 : incomplete_tail(data)).sliced(bom_size);
        const qsizetype start = text.size();
        text = strict_ ? decode_valid_utf8(complete, std::move(text)) : decode_lossy(complete, std::move(text));
        // 每个多字节字符解码后都会变短，长度不变就是纯 ASCII。
        if (first_non_ascii_ < 0 && (text.isNull() || text.size() - start < complete.size()))
        {
            const auto found = std::find_if(complete.begin(), complete.end(), [](unsigned char ch) { return ch >= 0x80; });
            first_non_ascii_ = offset_ + bom_size + std::distance(complete.begin(), found);
        }
        const qsizetype consumed = bom_size + complete.size();
        offset_ += consumed;
        return text.isNull() ? kInvalid : consumed;
    }

    // 块末不完整字符的长度。四个后续字节之前的字符必定已经结束。
    static qsizetype incomplete_tail(QByteArrayView data)
    {
        for (qsizetype length = 1; length <= std::min<qsizetype>(4, data.size()); ++length)
        {
            if ((data[data.size() - length] & 0xC0) != 0x80)
            {
                return length;
            }
        }
        return 0;
    }

   private:
    static QString decode_lossy(QByteArrayView data, QString decoded)
    {
        QStringDecoder decoder(QStringDecoder::Utf8, QStringDecoder::Flag::Stateless | QStringDecoder::Flag::ConvertInitialBom);
        const qsizetype start = decoded.size();
        decoded.resize(start + decoder.requiredSpace(data.size()));
        const auto end = decoder.appendToBuffer(decoded.data() + start, data);
        decoded.truncate(end - decoded.constData());
        return decoded;
    }

    bool strict_;
    qsizetype offset_ = 0;
    qsizetype first_non_ascii_ = -1;
};

// 阅读线程按原顺序提交正文。两个解码任务可以同时运行，三个槽位限制在途数据量。
class utf8_pipeline
{
   public:
    utf8_pipeline() { pool_.setMaxThreadCount(2); }

    static constexpr bool normalized = true;
    char* input_buffer() { return blocks_[sent_ % blocks_.size()].bytes.data(); }

    qsizetype decode(QByteArrayView data, bool last, QString& text)
    {
        const auto count = data.size() - (last ? 0 : utf8_decoder::incomplete_tail(data));
        auto input = data.first(count);
        if (sent_ == 0 && input.startsWith("\xEF\xBB\xBF"))
        {
            input = input.sliced(3);
        }
        auto& part = blocks_[sent_ % blocks_.size()];
        // UTF-8 的回车独占一个字节，分派前就能确定下一块是否接续换行。
        const bool after_cr = std::exchange(after_cr_, input.endsWith('\r'));
        pool_.start([&part, input, after_cr]()
        {
            part.text.resize(0);
            part.text = decode_valid_utf8(input, std::move(part.text));
            if (part.text.contains(QChar::Null))
            {
                part.text = QString();
            }
            else if (!part.text.isNull())
            {
                normalize_newlines(part.text, 0, after_cr);
            }
            part.ready.release();
        });
        ++sent_;

        while (received_ < sent_ && (last || sent_ - received_ == blocks_.size()))
        {
            auto& next = blocks_[received_++ % blocks_.size()];
            next.ready.acquire();
            if (next.text.isNull())
            {
                return utf8_decoder::kInvalid;
            }
            text.append(QStringView(next.text));
        }
        return count;
    }

   private:
    struct block
    {
        QByteArray bytes = QByteArray(kBlockSize, Qt::Uninitialized);
        QString text;
        QSemaphore ready;
    };
    std::array<block, 3> blocks_;
    bool after_cr_ = false;
    size_t sent_ = 0;
    size_t received_ = 0;
    QThreadPool pool_;    // 先等解码结束，再释放输入和输出缓冲区
};

enum class read_status
{
    complete,
    rejected,       // 解码器不接受
    interrupted,    // 取消、读取出错或文件大小有变
};

struct serial_decoder
{
    static constexpr bool normalized = false;
    std::function<qsizetype(QByteArrayView, bool, QString&)> decode;
    QByteArray input = QByteArray(kBlockSize, Qt::Uninitialized);

    char* input_buffer() { return input.data(); }
};

template <class Decoder>
static read_status decode_blocks(QFile& file, qsizetype size, const std::atomic_bool& cancelled, text_builder& builder, Decoder&& decoder)
{
    if (!file.seek(0))
    {
        return read_status::interrupted;
    }
    builder.restart();
    text_hasher::worker worker;
    char* block = decoder.input_buffer();
    qsizetype carry = 0;
    qsizetype remaining = size;
    while (remaining > 0)
    {
        const qsizetype count = std::min(remaining, kBlockSize - carry);
        if (cancelled || file.read(block + carry, count) != count)
        {
            return read_status::interrupted;
        }
        remaining -= count;
        const QByteArrayView data(block, carry + count);
        const qsizetype consumed = decoder.decode(data, remaining == 0, builder.buffer());
        if (consumed < 0 || (consumed == 0 && remaining > 0))    // 整块都没有进展时，继续读也不会有结果
        {
            return read_status::rejected;
        }
        builder.commit(worker, decoder.normalized);
        carry = data.size() - consumed;
        block = decoder.input_buffer();
        std::memmove(block, data.data() + consumed, static_cast<size_t>(carry));
    }
    return !cancelled && file.atEnd() ? read_status::complete : read_status::interrupted;
}

static bool append_utf16(QByteArrayView data, bool little_endian, QString& text)
{
    const qsizetype begin = text.size();
    const qsizetype units = data.size() / 2;
    text.resize(begin + units);
    auto* target = text.data() + begin;
    if (little_endian)
    {
        qFromLittleEndian<quint16>(data.data(), units, target);
    }
    else
    {
        qFromBigEndian<quint16>(data.data(), units, target);
    }
    if (is_valid_utf16(QStringView(target, units)))
    {
        return true;
    }
    text.truncate(begin);
    return false;
}

// 分块读取大文件，判断编码的顺序与 detect_encoding 相同。没有结果时由调用方处理取消和错误，或整份读取。
static std::optional<LoadedText> read_large_text(QFile& file, qsizetype size, const std::atomic_bool& cancelled, QString previous, bool with_hash)
{
    const QByteArray head = file.read(kDetectionHeadSize);
    std::string name = detect_unicode(head, size);
    text_builder builder(std::move(previous), (code_unit_size(name) == 2 ? size / 2 : size) + 1, with_hash);    // 解码器要求多留一个字符

    const auto serial = [&](auto decode)
    {
        return decode_blocks(file, size, cancelled, builder, serial_decoder{decode});
    };
    const auto decode_utf8 = [&](utf8_decoder& decoder)
    {
        return serial([&decoder](QByteArrayView data, bool last, QString& text) { return decoder.decode(data, last, text); });
    };
    if (name.empty() || name == "UTF-8")
    {
        constexpr qsizetype parallel_threshold = 8 * 1024 * 1024;
        if (size >= parallel_threshold && QThread::idealThreadCount() >= 4 && !head.contains('\0') &&
            std::any_of(head.cbegin(), head.cend(), [](unsigned char c) { return c >= 0x80; }))
        {
            utf8_pipeline pipeline;
            const auto status = decode_blocks(file, size, cancelled, builder, pipeline);
            if (status == read_status::complete)
            {
                return builder.finish("UTF-8");
            }
            if (status == read_status::interrupted)
            {
                return {};
            }
        }
        utf8_decoder decoder(true);
        const auto status = decode_utf8(decoder);
        if (status == read_status::interrupted)
        {
            return {};
        }
        const bool ascii_only = decoder.first_non_ascii() < 0;
        if (name.empty() && status == read_status::rejected)
        {
            name = detect_weak_utf16(head, size);
        }
        if (name.empty() && (status == read_status::rejected || ascii_only))
        {
            if (!file.seek(ascii_only ? 0 : decoder.first_non_ascii()))
            {
                return {};
            }
            name = detect_legacy_encoding(file.read(kDetectionSampleSize));
        }
        if (status == read_status::complete && (name.empty() || name == "UTF-8"))
        {
            return builder.finish("UTF-8");
        }
    }

    if (name == "UTF-8")
    {
        utf8_decoder decoder(false);
        if (decode_utf8(decoder) != read_status::complete)
        {
            return {};
        }
        return builder.finish(std::move(name));
    }
    iconv_decoder decoder(name);
    const bool utf16 = name == "UTF-16LE" || name == "UTF-16BE";
    const auto decode = [&](QByteArrayView data, bool, QString& text)
    {
        if (utf16 && append_utf16(data, name == "UTF-16LE", text))
        {
            return data.size() - data.size() % 2;
        }
        // 代理对跨块或输入损坏时由 iconv 确定该保留或跳过多少字节。
        return decoder.decode(data, text);
    };
    if (!decoder.is_valid() || serial(decode) != read_status::complete)
    {
        return {};
    }
    return builder.finish(std::move(name));
}

static LoadedText read_text(QFile& file, const std::atomic_bool& cancelled, QString previous, bool with_hash)
{
    constexpr qint64 max_bytes = 128 * 1024 * 1024;
    const qint64 size = file.size();
    if (size > max_bytes)
    {
        return {{}, {}, QStringLiteral("文件大小超过 128 MiB")};
    }
    if (size > kBlockSize && !file.isSequential())
    {
        auto loaded = read_large_text(file, size, cancelled, std::exchange(previous, {}), with_hash);
        if (cancelled)
        {
            return {};
        }
        if (file.error() != QFileDevice::NoError)
        {
            return {{}, {}, file.errorString()};
        }
        if (loaded)
        {
            return *std::move(loaded);
        }
        if (!file.seek(0))
        {
            return {{}, {}, file.errorString()};
        }
    }
    QByteArray data = file.read(size);
    if (!file.atEnd() && file.error() == QFileDevice::NoError)
    {
        data.append(file.read(max_bytes + 1 - data.size()));
    }
    if (file.error() != QFileDevice::NoError)
    {
        return {{}, {}, file.errorString()};
    }
    if (data.size() > max_bytes)
    {
        return {{}, {}, QStringLiteral("文件大小超过 128 MiB")};
    }
    if (cancelled)
    {
        return {};
    }
    auto loaded = decode_text(data);
    if (loaded.text.contains(QChar::Null))
    {
        return not_plain_text();
    }
    if (!previous.isEmpty() && loaded.text.startsWith(previous))
    {
        loaded.change = loaded.text.size() == previous.size() ? text_change::unchanged : text_change::appended;
    }
    return loaded;
}

LoadedText load_text_file(const QString& file_path, const std::atomic_bool& cancelled, QString previous, bool with_hash)
{
    const QFileInfo info(file_path);
    if (info.exists() && !info.isFile())
    {
        return not_plain_text();
    }
    QFile file(file_path);
    if (!file.open(QIODevice::ReadOnly))
    {
        return {{}, {}, file.errorString()};
    }
    auto loaded = read_text(file, cancelled, std::move(previous), with_hash);
    if (cancelled || !loaded.error.isEmpty())
    {
        return loaded;
    }
    if (QStringView(loaded.text).trimmed().isEmpty())
    {
        return {{}, {}, QStringLiteral("文件没有正文")};
    }
    return loaded;
}

}    // namespace encoding
}    // namespace txtreader
