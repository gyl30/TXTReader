#include "encoding_detector.h"

#include <algorithm>
#include <memory>
#include <type_traits>

#include <QStringDecoder>
#include <uchardet/uchardet.h>

#include "../../log.h"

namespace txtreader
{
namespace encoding
{

static const char* const kDefaultEncoding = "UTF-8";
static constexpr qsizetype kSampleSize = 1024 * 1024;

static std::string encoding_from_bom(const QByteArray& data)
{
    if (data.startsWith("\xEF\xBB\xBF"))
    {
        return "UTF-8";
    }
    if (data.startsWith(QByteArray("\xFF\xFE\x00\x00", 4)))
    {
        return "UTF-32LE";
    }
    if (data.startsWith(QByteArray("\x00\x00\xFE\xFF", 4)))
    {
        return "UTF-32BE";
    }
    if (data.startsWith("\xFF\xFE"))
    {
        return "UTF-16LE";
    }
    if (data.startsWith("\xFE\xFF"))
    {
        return "UTF-16BE";
    }
    return {};
}

static bool is_valid_utf8(const QByteArray& data)
{
    QStringDecoder decoder(QStringDecoder::Utf8, QStringDecoder::Flag::Stateless);
    const QString decoded = decoder(data);
    return !decoder.hasError();
}

static std::string detect_with_uchardet(const char* data, qsizetype size)
{
    const std::unique_ptr<std::remove_pointer_t<uchardet_t>, decltype(&uchardet_delete)> detector(uchardet_new(), &uchardet_delete);
    if (uchardet_handle_data(detector.get(), data, static_cast<size_t>(size)) != 0)
    {
        LOG_ERROR("uchardet handle data failed");
        return {};
    }
    uchardet_data_end(detector.get());
    return uchardet_get_charset(detector.get());
}

std::string detect_encoding(const QByteArray& data)
{
    const std::string bom_encoding = encoding_from_bom(data);
    if (!bom_encoding.empty())
    {
        return bom_encoding;
    }

    // 文件开头可能是很长的英文或分隔线，从第一个非 ASCII 字节开始取样才有判断依据。
    const auto first_non_ascii = std::find_if(data.begin(), data.end(), [](char c) { return static_cast<unsigned char>(c) >= 0x80; });
    const bool ascii_only = first_non_ascii == data.end();
    if (!ascii_only && is_valid_utf8(data))
    {
        return kDefaultEncoding;
    }

    const qsizetype sample_start = ascii_only ? 0 : std::distance(data.begin(), first_non_ascii);
    const qsizetype sample_size = std::min(kSampleSize, data.size() - sample_start);
    const std::string encoding = detect_with_uchardet(data.constData() + sample_start, sample_size);
    if (encoding.empty() || encoding == "ASCII")
    {
        return kDefaultEncoding;
    }
    return encoding;
}

}    // namespace encoding
}    // namespace txtreader
