#include "text_loader.h"

#include <algorithm>
#include <cerrno>
#include <cstring>
#include <exception>
#include <memory>
#include <type_traits>
#include <utility>

#include <QFile>
#include <QFileInfo>
#include <QtEndian>
#include <boost/locale.hpp>
#include <iconv.h>

#include "../../log.h"
#include "encoding_detector.h"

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

// 整块转换，跳过无法识别的字节。编码不受支持时返回 null。
static QString convert_with_iconv(const QByteArray& data, const std::string& encoding)
{
    const iconv_t handle = iconv_open(kUtf16Native, encoding.c_str());
    if (handle == reinterpret_cast<iconv_t>(-1))
    {
        return {};
    }
    const std::unique_ptr<std::remove_pointer_t<iconv_t>, decltype(&iconv_close)> converter(handle, &iconv_close);

    QString text(data.size() + 1, Qt::Uninitialized);
    qsizetype written = 0;
    char* input = const_cast<char*>(data.constData());    // iconv 的接口不带 const，但不会改写输入
    size_t input_left = static_cast<size_t>(data.size());
    while (input_left > 0)
    {
        char* output = reinterpret_cast<char*>(text.data() + written);
        size_t output_left = static_cast<size_t>(text.size() - written) * sizeof(QChar);
        const size_t converted = iconv(converter.get(), &input, &input_left, &output, &output_left);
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
        else if (error == EILSEQ && input_left > 0)    // glibc 对个别 UHC 字节会先消费完输入再报错
        {
            const size_t skipped = std::min(input_left, code_unit_size(encoding));
            input += skipped;
            input_left -= skipped;
        }
        else
        {
            break;    // 输入已用完，或末尾是不完整的字符
        }
    }
    text.resize(written);
    return text;
}

static QString convert_to_unicode(const QByteArray& data, const std::string& encoding)
{
    if (encoding == "UTF-8")
    {
        return QString::fromUtf8(data);
    }
    const QString text = convert_with_iconv(data, encoding);
    if (!text.isNull())
    {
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

static void normalize_newlines(QString& text)
{
    const qsizetype first_cr = text.indexOf(u'\r');
    if (first_cr < 0)
    {
        return;
    }

    QChar* chars = text.data();
    const qsizetype size = text.size();
    qsizetype written = first_cr;
    for (qsizetype read = first_cr; read < size; ++read)
    {
        QChar ch = chars[read];
        if (ch == u'\r')
        {
            ch = u'\n';
            if (read + 1 < size && chars[read + 1] == u'\n')
            {
                ++read;
            }
        }
        chars[written++] = ch;
    }
    text.truncate(written);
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

static constexpr qsizetype kBlockSize = 2 * 1024 * 1024;

static LoadedText try_read_utf8(QFile& file, qsizetype size, const std::atomic_bool& cancelled, QString previous)
{
    QByteArray block(kBlockSize, Qt::Uninitialized);
    QString text;
    qsizetype matched = 0;
    qsizetype carry = 0;
    qsizetype remaining = size;
    while (remaining > 0 && !cancelled)
    {
        const qsizetype count = std::min(remaining, kBlockSize - carry);
        if (file.read(block.data() + carry, count) != count)
        {
            return {};
        }
        QByteArrayView bytes(block.constData(), carry + count);
        if (remaining == size)
        {
            // 有零字节时可能是 UTF-16，纯 ASCII 样本也可能是旧编码，保留原有探测顺序。
            if (bytes.contains('\0') || std::none_of(bytes.begin(), bytes.end(), [](unsigned char ch) { return ch >= 0x80; }))
            {
                return {};
            }
            if (bytes.startsWith("\xEF\xBB\xBF"))
            {
                bytes = bytes.sliced(3);
            }
            if (previous.isEmpty())
            {
                text.reserve(size);
            }
        }
        remaining -= count;

        // 非末块的最后一个字符可能不完整，连同起始字节移到下一块。
        carry = 0;
        if (remaining > 0)
        {
            carry = 1;
            while (carry < 4 && (bytes[bytes.size() - carry] & 0xC0) == 0x80)
            {
                ++carry;
            }
        }
        text = decode_valid_utf8(bytes.chopped(carry), std::move(text));
        if (text.isNull())
        {
            return {};
        }
        if (!previous.isEmpty())
        {
            if (QStringView(previous).mid(matched, text.size()) == text)
            {
                matched += text.size();
                text.clear();
            }
            else
            {
                previous.truncate(matched);
                previous += text;
                text = std::move(previous);
                previous.clear();
            }
        }
        std::memmove(block.data(), bytes.end() - carry, carry);
    }
    if (!file.atEnd())
    {
        return {};
    }
    if (!previous.isEmpty())
    {
        if (matched == previous.size() && !previous.startsWith(QChar(0xFEFF)))
        {
            return {std::move(previous), "UTF-8", {}, true};
        }
        previous.truncate(matched);
        text = std::move(previous);
    }
    return normalize_text({std::move(text), "UTF-8", {}});
}

static LoadedText read_text(QFile& file, const std::atomic_bool& cancelled, QString previous)
{
    constexpr qint64 max_bytes = 128 * 1024 * 1024;
    const qint64 size = file.size();
    if (size > max_bytes)
    {
        return {{}, {}, QStringLiteral("文件大小超过 128 MiB")};
    }
    if (size > kBlockSize && !file.isSequential())
    {
        auto loaded = try_read_utf8(file, size, cancelled, std::move(previous));
        if (cancelled)
        {
            return {};
        }
        if (file.error() != QFileDevice::NoError)
        {
            return {{}, {}, file.errorString()};
        }
        if (!loaded.text.isNull())
        {
            return loaded;
        }
        if (!file.seek(0))
        {
            return {{}, {}, file.errorString()};
        }
    }
    previous.clear();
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
    return cancelled ? LoadedText{} : decode_text(data);
}

LoadedText load_text_file(const QString& file_path, const std::atomic_bool& cancelled, QString previous)
{
    const QFileInfo info(file_path);
    if (info.exists() && !info.isFile())
    {
        return {{}, {}, QStringLiteral("请选择普通文本文件")};
    }
    QFile file(file_path);
    if (!file.open(QIODevice::ReadOnly))
    {
        return {{}, {}, file.errorString()};
    }
    auto loaded = read_text(file, cancelled, std::move(previous));
    if (cancelled || !loaded.error.isEmpty())
    {
        return loaded;
    }
    if (QStringView(loaded.text).trimmed().isEmpty())
    {
        return {{}, {}, QStringLiteral("文件没有正文")};
    }
    if (loaded.text.contains(QChar::Null))
    {
        return {{}, {}, QStringLiteral("请选择普通文本文件")};
    }
    return loaded;
}

}    // namespace encoding
}    // namespace txtreader
