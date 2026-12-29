#ifndef TXTREADER_TEXT_LOADER_H
#define TXTREADER_TEXT_LOADER_H

#include <atomic>
#include <string>

#include <QByteArray>
#include <QString>

namespace txtreader
{
namespace encoding
{

struct LoadedText
{
    QString text;
    std::string encoding;
    QString error;    // 非空表示读取失败
    bool unchanged = false;
};

// 解码后的文本不含 BOM，换行统一为 \n。previous 是上次成功读取的正文，一致时沿用并标记 unchanged。
LoadedText decode_text(const QByteArray& data);
LoadedText load_text_file(const QString& file_path, const std::atomic_bool& cancelled = false, QString previous = {});

}    // namespace encoding
}    // namespace txtreader

#endif    // TXTREADER_TEXT_LOADER_H
