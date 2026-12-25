#ifndef TXTREADER_FILE_NAME_REPAIR_H
#define TXTREADER_FILE_NAME_REPAIR_H

#include <QString>

namespace txtreader
{
namespace encoding
{

// 还原因编码读错而变成乱码的中文文件名，仅供显示。没有把握的名字原样返回。
QString repair_file_name(const QString& name);

}    // namespace encoding
}    // namespace txtreader

#endif    // TXTREADER_FILE_NAME_REPAIR_H
