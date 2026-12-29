#ifndef TXTREADER_TEXT_LOADER_H
#define TXTREADER_TEXT_LOADER_H

#include <atomic>
#include <future>
#include <memory>
#include <string>

#include <QByteArray>
#include <QCryptographicHash>
#include <QString>

namespace txtreader
{
namespace encoding
{

// 正文 UTF-16 数据的 SHA-1。读取大文件时在后台先算一部分，读完后再接着算。
class text_hasher
{
   public:
    // 已传入的正文不能再变，只能在末尾增长。攒够一段且上一段已算完才会启动，不等待。
    void advance(const QString& text);
    // 算完剩余部分，取消时返回空。只能调用一次。
    QByteArray finish(const QString& text, const std::atomic_bool& cancelled);

   private:
    QCryptographicHash hash_{QCryptographicHash::Sha1};
    qsizetype hashed_bytes_ = 0;
    QByteArray chunk_;    // 后台只读这份副本，正文可以继续增长
    std::future<void> pending_;    // 最后声明，析构时先等它结束
};

struct LoadedText
{
    QString text;
    std::string encoding;
    QString error;    // 非空表示读取失败
    bool unchanged = false;
    std::unique_ptr<text_hasher> hasher;    // 已算了一部分的 text 摘要，可能为空
};

// 解码后的文本不含 BOM，换行统一为 \n。previous 是上次成功读取的正文，一致时沿用并标记 unchanged。
// with_hash 表示随后要算正文摘要，没有 previous 的大文件会边读边算。
LoadedText decode_text(const QByteArray& data);
LoadedText load_text_file(const QString& file_path, const std::atomic_bool& cancelled = false, QString previous = {}, bool with_hash = false);

}    // namespace encoding
}    // namespace txtreader

#endif    // TXTREADER_TEXT_LOADER_H
