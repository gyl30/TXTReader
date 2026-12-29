#ifndef TXTREADER_ENCODING_DETECTOR_H
#define TXTREADER_ENCODING_DETECTOR_H

#include <string>

#include <QByteArray>
#include <QByteArrayView>
#include <QString>

namespace txtreader
{
namespace encoding
{

struct DetectedEncoding
{
    std::string name;
    QString decoded;    // 校验 UTF-8 时已解码的正文，其他路径为 null。
};

DetectedEncoding detect_encoding(const QByteArray& data);

// 供分块读取使用的各步判断，依次为 detect_unicode、校验 UTF-8、detect_weak_utf16、detect_legacy_encoding。
// head 是文件开头，至少 kDetectionHeadSize 字节或整个文件，size 是文件总长度。没有结论时返回空串。
constexpr qsizetype kDetectionHeadSize = 8 * 1024;
constexpr qsizetype kDetectionSampleSize = 1024 * 1024;
std::string detect_unicode(QByteArrayView head, qsizetype size);
// 特征较弱，只能用于已确认不是 UTF-8 的数据。
std::string detect_weak_utf16(QByteArrayView head, qsizetype size);
// sample 从第一个非 ASCII 字节开始，全是 ASCII 时从文件开头开始。
std::string detect_legacy_encoding(QByteArrayView sample);

// 追加完整的 UTF-8 字符，保留块内的 BOM。非法输入返回 null，丢弃已有前缀。
QString decode_valid_utf8(QByteArrayView data, QString decoded = {});

}    // namespace encoding
}    // namespace txtreader

#endif    // TXTREADER_ENCODING_DETECTOR_H
