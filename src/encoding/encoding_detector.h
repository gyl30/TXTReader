#ifndef TXTREADER_ENCODING_DETECTOR_H
#define TXTREADER_ENCODING_DETECTOR_H

#include <string>

#include <QByteArray>

namespace txtreader
{
namespace encoding
{

// 返回可直接交给解码器的编码名，无法判断时返回 UTF-8。
std::string detect_encoding(const QByteArray& data);

}    // namespace encoding
}    // namespace txtreader

#endif    // TXTREADER_ENCODING_DETECTOR_H
