#include "encoding_detector.h"

#include <algorithm>
#include <cstdint>
#include <memory>
#include <type_traits>
#include <utility>

#include <QStringDecoder>
#include <uchardet/uchardet.h>
#ifdef TXTREADER_HAS_ICU
#include <unicode/ustring.h>
#endif

#include "../../log.h"

namespace txtreader
{
namespace encoding
{

static const char* const kDefaultEncoding = "UTF-8";

static std::string encoding_from_bom(QByteArrayView data)
{
    if (data.startsWith("\xEF\xBB\xBF"))
    {
        return "UTF-8";
    }
    if (data.startsWith(QByteArrayView("\xFF\xFE\x00\x00", 4)))
    {
        return "UTF-32LE";
    }
    if (data.startsWith(QByteArrayView("\x00\x00\xFE\xFF", 4)))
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

static bool non_ascii(unsigned char byte) { return byte >= 0x80; }

#ifdef TXTREADER_HAS_ICU
// Qt 处理 ASCII 更快。避开可能很长的文件头，在正文的三处取样。
static bool prefer_icu_utf8(QByteArrayView data)
{
    if (data.size() < 1024 * 1024 || data.size() > INT32_MAX)
    {
        return false;
    }
    constexpr qsizetype block_size = 1024;
    qsizetype high_bytes = 0;
    for (int i = 1; i <= 3; ++i)
    {
        const char* block = data.constData() + (data.size() / 4) * i;
        high_bytes += std::count_if(block, block + block_size, non_ascii);
    }
    return high_bytes > 3 * block_size / 2;
}
#endif

QString decode_valid_utf8(QByteArrayView data, QString decoded)
{
    const auto start = decoded.size();
#ifdef TXTREADER_HAS_ICU
    if (prefer_icu_utf8(data))
    {
        const auto size = static_cast<int32_t>(data.size());
        decoded.resize(start + size);
        int32_t written = 0;
        UErrorCode error = U_ZERO_ERROR;
        u_strFromUTF8(reinterpret_cast<UChar*>(decoded.data() + start), size, &written, data.constData(), size, &error);
        if (U_FAILURE(error))
        {
            return {};
        }
        decoded.truncate(start + written);
        return decoded;
    }
#endif
    QStringDecoder decoder(QStringDecoder::Utf8, QStringDecoder::Flag::Stateless | QStringDecoder::Flag::ConvertInitialBom);
    decoded.resize(start + decoder.requiredSpace(data.size()));
    const auto end = decoder.appendToBuffer(decoded.data() + start, data);
    if (decoder.hasError())
    {
        return {};
    }
    decoded.truncate(end - decoded.constData());
    return decoded;
}

// 下标 0 表示低字节在前，1 表示高字节在前。
struct utf16_features
{
    qsizetype pairs = 0;
    qsizetype count[2] = {};
    qsizetype han[2] = {};
    bool space[2] = {};
};

// “一”等汉字也会在另一侧带零，因此不能要求所有零字节都在同一侧。不可能是 UTF-16 时各项为零。
static utf16_features collect_utf16_features(QByteArrayView head, qsizetype size)
{
    if (size % 2 != 0)
    {
        return {};
    }
    utf16_features features;
    features.pairs = std::min(kDetectionHeadSize, head.size()) / 2;
    for (qsizetype i = 0; i < features.pairs; ++i)
    {
        const char* pair = head.data() + 2 * i;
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
                ++features.han[side];
            }
            const bool whitespace = ch == ' ' || ch == '\n' || ch == '\r' || ch == '\t' || ch == '\f';
            if (!pair[1 - side] && (whitespace || (ch >= ' ' && ch <= '~')))
            {
                ++features.count[side];
                features.space[side] |= whitespace;
            }
        }
    }
    return features;
}

static const char* utf16_name(int side) { return side == 0 ? "UTF-16LE" : "UTF-16BE"; }

std::string detect_unicode(QByteArrayView head, qsizetype size)
{
    if (auto bom_encoding = encoding_from_bom(head); !bom_encoding.empty())
    {
        return bom_encoding;
    }
    const auto features = collect_utf16_features(head, size);
    const auto& count = features.count;
    for (int side = 0; side < 2; ++side)
    {
        if (count[side] >= 2 && count[side] >= 2 * count[1 - side] && (features.space[side] || count[side] == features.pairs))
        {
            return utf16_name(side);
        }
    }
    return {};
}

// 短中文标题可能只有一个空格或换行。
std::string detect_weak_utf16(QByteArrayView head, qsizetype size)
{
    const auto features = collect_utf16_features(head, size);
    for (int side = 0; side < 2; ++side)
    {
        if (features.space[side] && !features.space[1 - side] && features.han[side] >= 2)
        {
            return utf16_name(side);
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

std::string detect_legacy_encoding(QByteArrayView sample)
{
    const std::string encoding = detect_with_uchardet(sample.data(), sample.size());
    if (encoding == "BIG5")
    {
        return "Big5";
    }
    if (encoding == "EUC-JP" || encoding == "SHIFT_JIS" || encoding == "EUC-KR" || encoding == "UHC")
    {
        return encoding;
    }
    if (const auto chinese = detect_short_chinese(sample.data(), sample.size()); !chinese.empty())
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
    if (auto unicode = detect_unicode(data, data.size()); !unicode.empty())
    {
        return {std::move(unicode), {}};
    }

    // 文件开头可能是很长的英文或分隔线，从第一个非 ASCII 字节开始取样才有判断依据。
    const auto first_non_ascii = std::find_if(data.begin(), data.end(), non_ascii);
    const bool ascii_only = first_non_ascii == data.end();
    if (!ascii_only)
    {
        if (auto text = decode_valid_utf8(data); !text.isNull())
        {
            return {kDefaultEncoding, std::move(text)};
        }
        if (auto utf16 = detect_weak_utf16(data, data.size()); !utf16.empty())
        {
            return {std::move(utf16), {}};
        }
    }

    const qsizetype sample_start = ascii_only ? 0 : std::distance(data.begin(), first_non_ascii);
    const qsizetype sample_size = std::min(kDetectionSampleSize, data.size() - sample_start);
    return {detect_legacy_encoding(QByteArrayView(data).sliced(sample_start, sample_size)), {}};
}

}    // namespace encoding
}    // namespace txtreader
