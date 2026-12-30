#pragma once

#include <QStringView>

namespace txtreader::encoding
{

inline bool is_valid_utf16(QStringView text)
{
    constexpr qsizetype block_size = 4096;
    for (qsizetype start = 0; start < text.size();)
    {
        auto block = text.mid(start, block_size);
        bool has_surrogate = false;
        for (const QChar ch : block)
        {
            has_surrogate |= ch.isSurrogate();
        }
        if (has_surrogate)
        {
            if (block.back().isHighSurrogate())
            {
                block = text.mid(start, block.size() + 1);
            }
            if (!block.isValidUtf16())
            {
                return false;
            }
        }
        start += block.size();
    }
    return true;
}

}    // namespace txtreader::encoding
