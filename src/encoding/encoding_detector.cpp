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

static QString decode_valid_utf8(const QByteArray& data)
{
    QStringDecoder decoder(QStringDecoder::Utf8, QStringDecoder::Flag::Stateless);
    const QString decoded = decoder(data);
    return decoder.hasError() ? QString() : decoded;
}

// “一”等汉字也会在另一侧带零，因此不能要求所有零字节都在同一侧。
static std::string detect_utf16(const QByteArray& data)
{
    if (data.size() % 2 != 0)
    {
        return {};
    }
    const qsizetype pairs = std::min<qsizetype>(4096, data.size() / 2);
    qsizetype count[2] = {};
    qsizetype han[2] = {};
    bool space[2] = {};
    for (qsizetype i = 0; i < pairs; ++i)
    {
        const char* pair = data.constData() + 2 * i;
        if (!pair[0] && !pair[1])
        {
            return {};
        }
        for (int side = 0; side < 2; ++side)
        {
            const char ch = pair[side];
            const auto high = static_cast<unsigned char>(pair[1 - side]);
            if (high >= 0x4E && high <= 0x9F)
            {
                ++han[side];
            }
            const bool whitespace = ch == ' ' || ch == '\n' || ch == '\r' || ch == '\t' || ch == '\f';
            if (!pair[1 - side] && (whitespace || (ch >= ' ' && ch <= '~')))
            {
                ++count[side];
                space[side] |= whitespace;
            }
        }
    }
    for (int side = 0; side < 2; ++side)
    {
        if (count[side] >= 2 && count[side] >= 2 * count[1 - side] && (space[side] || count[side] == pairs))
        {
            return side == 0 ? "UTF-16LE" : "UTF-16BE";
        }
    }
    // 短中文标题可能只有一个空格或换行，弱特征不能覆盖原本有效的 UTF-8。
    for (int side = 0; side < 2; ++side)
    {
        if (space[side] && !space[1 - side] && han[side] >= 2 && decode_valid_utf8(data).isNull())
        {
            return side == 0 ? "UTF-16LE" : "UTF-16BE";
        }
    }
    return {};
}

// 统计样本很短时，只有所有双字节都落入常用字区或标点区才优先按中文解码。
static std::string detect_short_chinese(const char* data, qsizetype size)
{
    if (size > 64)
    {
        return {};
    }
    int gb = 0;
    int big5 = 0;
    int pairs = 0;
    for (qsizetype i = 0; i < size; ++i)
    {
        const auto lead = static_cast<unsigned char>(data[i]);
        if (lead < 0x80)
        {
            continue;
        }
        if (++i == size)
        {
            return {};
        }
        const auto trail = static_cast<unsigned char>(data[i]);
        const bool high = trail >= 0xA1 && trail <= 0xFE;
        if ((lead == 0xA1 || lead == 0xA3) && high)
        {
            continue;
        }
        ++pairs;
        if (lead >= 0xB0 && lead <= 0xD7 && high)
        {
            ++gb;
        }
        if (lead >= 0xA4 && lead <= 0xC6 && (high || (trail >= 0x40 && trail <= 0x7E)))
        {
            ++big5;
        }
    }
    if (pairs < 2)
    {
        return {};
    }
    if (gb == pairs)
    {
        return "GB18030";
    }
    return big5 == pairs ? "Big5" : "";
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

static std::string detect_legacy_encoding(const char* sample, qsizetype sample_size)
{
    const std::string encoding = detect_with_uchardet(sample, sample_size);
    if (encoding == "BIG5")
    {
        return "Big5";
    }
    if (encoding == "EUC-JP" || encoding == "SHIFT_JIS" || encoding == "EUC-KR" || encoding == "UHC")
    {
        return encoding;
    }
    if (const auto chinese = detect_short_chinese(sample, sample_size); !chinese.empty())
    {
        return chinese;
    }
    if (encoding.empty() || encoding == "ASCII")
    {
        return kDefaultEncoding;
    }
    return encoding;
}

DetectedEncoding detect_encoding(const QByteArray& data)
{
    const std::string bom_encoding = encoding_from_bom(data);
    if (!bom_encoding.empty())
    {
        return {bom_encoding, {}};
    }
    if (const auto utf16 = detect_utf16(data); !utf16.empty())
    {
        return {utf16, {}};
    }

    // 文件开头可能是很长的英文或分隔线，从第一个非 ASCII 字节开始取样才有判断依据。
    const auto first_non_ascii = std::find_if(data.begin(), data.end(), [](char c) { return static_cast<unsigned char>(c) >= 0x80; });
    const bool ascii_only = first_non_ascii == data.end();
    if (!ascii_only)
    {
        if (const auto text = decode_valid_utf8(data); !text.isNull())
        {
            return {kDefaultEncoding, text};
        }
    }

    const qsizetype sample_start = ascii_only ? 0 : std::distance(data.begin(), first_non_ascii);
    const qsizetype sample_size = std::min(kSampleSize, data.size() - sample_start);
    return {detect_legacy_encoding(data.constData() + sample_start, sample_size), {}};
}

}    // namespace encoding
}    // namespace txtreader
