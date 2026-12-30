#ifndef TXTREADER_CHAPTER_PARSER_H
#define TXTREADER_CHAPTER_PARSER_H

#include <atomic>

#include <QList>
#include <QString>

#include "chapter_info.h"

namespace txtreader
{
namespace parser
{

QString default_chapter_regex();

// 以前版本的默认规则。配置里存着它们时，应当换成现在的默认规则。
bool is_former_default_chapter_regex(const QString& regex);

// 正则有效时返回空字符串。
QString chapter_regex_error(const QString& regex);

// 文件解码器已经验证了正文，直接建立目录。
QList<ChapterInfo> index_decoded_text(const QString& text, const QString& regex, const std::atomic_bool& cancelled);

// 章节首尾相接并覆盖全文；没有匹配时全文是一章，空文本或取消时没有章节。
QList<ChapterInfo> parse_chapters(const QString& text, const QString& regex, const std::atomic_bool& cancelled = false);

}    // namespace parser
}    // namespace txtreader

#endif    // TXTREADER_CHAPTER_PARSER_H
