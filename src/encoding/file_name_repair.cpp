#include "file_name_repair.h"

#include <algorithm>
#include <iterator>

#include <QByteArray>
#include <QtEndian>
#include <iconv.h>

namespace txtreader
{
namespace encoding
{

static constexpr const char* kUtf16Native = Q_BYTE_ORDER == Q_LITTLE_ENDIAN ? "UTF-16LE" : "UTF-16BE";
static constexpr const char* kWestern = "CP1252";

struct misreading
{
    const char* read_as;
    const char* actual;
};

// UTF-8 的校验最严格，同一种误读先按它还原。
static constexpr misreading kMisreadings[] = {
    {kWestern, "UTF-8"},
    {kWestern, "GB18030"},
    {"CP437", "UTF-8"},    // CP437 和 CP850 来自解压没有标明编码的 zip
    {"CP437", "GB18030"},
    {"CP850", "UTF-8"},
    {"CP850", "GB18030"},
    {"GB18030", "UTF-8"},
};

// CP1252 的 0x80 到 0x9F，0 表示未定义。
static constexpr char16_t kWesternHigh[] = {
    0x20AC, 0,      0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0,      0x017D, 0,
    0,      0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0,      0x017E, 0x0178,
};

// 至少连续两个汉字的字节。法语 créée 这类单词也含两个相邻的高位字符，不能当成乱码。
static constexpr int kMinimumHighRun = 4;

// 有任何无法转换的内容就返回空。
static QByteArray convert_strictly(QByteArray input, const char* from, const char* to)
{
    const iconv_t converter = iconv_open(to, from);
    if (converter == reinterpret_cast<iconv_t>(-1))
    {
        return {};
    }
    QByteArray output(input.size() * 4, Qt::Uninitialized);
    char* in = input.data();
    size_t in_left = static_cast<size_t>(input.size());
    char* out = output.data();
    size_t out_left = static_cast<size_t>(output.size());
    const bool converted = iconv(converter, &in, &in_left, &out, &out_left) != static_cast<size_t>(-1);
    iconv_close(converter);
    if (!converted)
    {
        return {};
    }
    output.chop(static_cast<qsizetype>(out_left));
    return output;
}

// Latin-1 和 CP1252 只在 0x80 到 0x9F 不同，各种软件混用两者，这里一并接受。
static QByteArray western_bytes(const QString& name)
{
    QByteArray bytes;
    for (const QChar ch : name)
    {
        const auto* high = std::find(std::begin(kWesternHigh), std::end(kWesternHigh), ch.unicode());
        if (ch.unicode() <= 0xFF)
        {
            bytes.append(static_cast<char>(ch.unicode()));
        }
        else if (high != std::end(kWesternHigh))
        {
            bytes.append(static_cast<char>(0x80 + std::distance(std::begin(kWesternHigh), high)));
        }
        else
        {
            return {};
        }
    }
    return bytes;
}

static QByteArray original_bytes(const QString& name, const char* read_as)
{
    if (read_as == kWestern)
    {
        return western_bytes(name);
    }
    return convert_strictly({reinterpret_cast<const char*>(name.utf16()), name.size() * qsizetype{sizeof(QChar)}}, kUtf16Native, read_as);
}

static bool has_high_run(const QByteArray& bytes)
{
    int run = 0;
    return std::any_of(bytes.begin(),
                       bytes.end(),
                       [&run](char byte)
                       {
                           run = static_cast<uchar>(byte) >= 0x80 ? run + 1 : 0;
                           return run >= kMinimumHighRun;
                       });
}

// 汉字、标点、ASCII 和全角字母。猜错编码时通常会冒出希腊、西里尔等文字或控制字符。
static bool belongs_in_chinese_name(QChar ch)
{
    if (ch.category() == QChar::Other_Control)
    {
        return false;
    }
    const auto script = ch.script();
    const bool plain_latin = script == QChar::Script_Latin && (ch.unicode() < 0x80 || ch.unicode() >= 0xFF00);
    return script == QChar::Script_Han || script == QChar::Script_Common || plain_latin;
}

static bool is_plausible_name(const QString& name)
{
    return std::all_of(name.begin(), name.end(), belongs_in_chinese_name) &&
           std::any_of(name.begin(), name.end(), [](QChar ch) { return ch.script() == QChar::Script_Han; });
}

QString repair_file_name(const QString& name)
{
    for (const misreading& candidate : kMisreadings)
    {
        const QByteArray bytes = original_bytes(name, candidate.read_as);
        if (!has_high_run(bytes))
        {
            continue;
        }
        const QByteArray utf16 = convert_strictly(bytes, candidate.actual, kUtf16Native);
        const QString repaired(reinterpret_cast<const QChar*>(utf16.constData()), utf16.size() / qsizetype{sizeof(QChar)});
        if (is_plausible_name(repaired))
        {
            return repaired;
        }
    }
    return name;
}

}    // namespace encoding
}    // namespace txtreader
