#ifndef TXTREADER_TEXT_LOADER_H
#define TXTREADER_TEXT_LOADER_H

#include <atomic>
#include <memory>
#include <string>

#include <QByteArray>
#include <QString>

namespace txtreader
{
namespace encoding
{

// 正文 UTF-16 数据的 SHA-1。读取大文件时在后台先算一部分，读完后再接着算。
class text_hasher
{
   public:
    class worker;
    text_hasher();
    ~text_hasher();

    // 算完剩余部分，取消时返回空。下一次调用前必须确认旧正文是新正文的完整前缀。
    QByteArray finish(const QString& text, const std::atomic_bool& cancelled);

   private:
    class digest;
    std::unique_ptr<digest> hash_;
    qsizetype hashed_bytes_ = 0;
};

enum class text_change
{
    replaced,
    unchanged,
    appended
};

struct LoadedText
{
    QString text;
    std::string encoding;
    QString error;    // 非空表示读取失败
    text_change change = text_change::replaced;
    std::unique_ptr<text_hasher> hasher{};    // 已算了一部分的 text 摘要，可能为空
};

// 解码后的文本不含 BOM，换行统一为 \n。previous 是上次成功读取的正文，一致时沿用并标记 unchanged。
// with_hash 表示随后要算正文摘要，没有 previous 的大文件会边读边算。
LoadedText decode_text(const QByteArray& data);
LoadedText load_text_file(const QString& file_path, const std::atomic_bool& cancelled = false, QString previous = {}, bool with_hash = false);

}    // namespace encoding
}    // namespace txtreader

#endif    // TXTREADER_TEXT_LOADER_H
