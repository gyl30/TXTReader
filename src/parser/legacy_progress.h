#ifndef TXTREADER_LEGACY_PROGRESS_H
#define TXTREADER_LEGACY_PROGRESS_H

#include <string>

#include <QString>

namespace txtreader
{
namespace parser
{

// 旧版本使用的默认章节正则，配置文件里可能还存着它。
QString legacy_default_chapter_regex();

// 旧版本按"章节序号 + 章内比例"保存进度，序号依赖当时的分章规则。
struct LegacyProgress
{
    QString regex;
    int chapter_index = 0;
    double ratio = 0.0;
};

// 按旧规则重新分章，把旧进度换算成文本偏移。
qsizetype legacy_progress_offset(const QString& text, const std::string& encoding, const LegacyProgress& progress);

}    // namespace parser
}    // namespace txtreader

#endif    // TXTREADER_LEGACY_PROGRESS_H
