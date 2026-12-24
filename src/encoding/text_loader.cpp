#include "text_loader.h"

#include <exception>

#include <QFile>
#include <boost/locale.hpp>

#include "../../log.h"
#include "encoding_detector.h"

namespace txtreader
{
namespace encoding
{

static QString convert_to_unicode(const QByteArray& data, const std::string& encoding)
{
    if (encoding == "UTF-8")
    {
        return QString::fromUtf8(data);
    }
    try
    {
        return QString::fromStdString(boost::locale::conv::to_utf<char>(data.constData(), data.constData() + data.size(), encoding));
    }
    catch (const std::exception& e)
    {
        LOG_ERROR("decode with {} failed, fallback to UTF-8: {}", encoding, e.what());
        return QString::fromUtf8(data);
    }
}

LoadedText decode_text(const QByteArray& data)
{
    LoadedText result;
    result.encoding = detect_encoding(data);
    result.text = convert_to_unicode(data, result.encoding);
    if (result.text.startsWith(QChar(0xFEFF)))
    {
        result.text.remove(0, 1);
    }
    result.text.replace("\r\n", "\n");
    result.text.replace('\r', '\n');
    return result;
}

LoadedText load_text_file(const QString& file_path)
{
    QFile file(file_path);
    if (!file.open(QIODevice::ReadOnly))
    {
        return {{}, {}, file.errorString()};
    }
    const QByteArray data = file.readAll();
    if (file.error() != QFileDevice::NoError)
    {
        return {{}, {}, file.errorString()};
    }
    return decode_text(data);
}

}    // namespace encoding
}    // namespace txtreader
