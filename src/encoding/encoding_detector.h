#ifndef TXTREADER_ENCODING_DETECTOR_H
#define TXTREADER_ENCODING_DETECTOR_H

#include <string>

#include <QByteArray>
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
// 输入必须以完整字符结束。保留块内的 BOM，非法 UTF-8 返回 null。
QString decode_valid_utf8(QByteArrayView data);

}    // namespace encoding
}    // namespace txtreader

#endif    // TXTREADER_ENCODING_DETECTOR_H
