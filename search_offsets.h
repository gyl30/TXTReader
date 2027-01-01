#ifndef TXTREADER_SEARCH_OFFSETS_H
#define TXTREADER_SEARCH_OFFSETS_H

#include <QList>
#include <QtAlgorithms>
#include <algorithm>
#include <array>
#include <limits>
#include <variant>

class search_offsets
{
    // 每页用同样的空间存 64 个相对位置，或覆盖连续 1024 字的命中位图。
    static constexpr int kWords = 16;
    static constexpr int kPositionsPerWord = sizeof(quint64) / sizeof(quint16);
    using positions = std::array<quint16, kWords * kPositionsPerWord>;
    using bitmap = std::array<quint64, kWords>;

    struct page
    {
        int base;
        int first;
        std::variant<positions, bitmap> data;

        int at(int rank) const
        {
            if (const auto* values = std::get_if<positions>(&data))
            {
                return base + (*values)[rank];
            }
            int offset = base;
            for (auto bits : std::get<bitmap>(data))
            {
                const int count = qPopulationCount(bits);
                if (rank < count)
                {
                    while (rank-- > 0)
                    {
                        bits &= bits - 1;
                    }
                    return offset + qCountTrailingZeroBits(bits);
                }
                offset += 64;
                rank -= count;
            }
            Q_UNREACHABLE();
        }
    };

   public:
    bool isEmpty() const { return count_ == 0; }
    int size() const { return count_; }

    void append(int offset)
    {
        if (!pages_.isEmpty())
        {
            auto& p = pages_.last();
            const int local = offset - p.base;
            const int rank = count_ - p.first;
            if (auto* values = std::get_if<positions>(&p.data); values && rank < int(values->size()) && local <= std::numeric_limits<quint16>::max())
            {
                (*values)[rank] = static_cast<quint16>(local);
                ++count_;
                return;
            }
        }
        pages_.append(page{offset, count_, positions{}});
        ++count_;
    }

    void append_mask(int begin, quint64 mask)
    {
        if (!mask)
        {
            return;
        }
        const int hits = qPopulationCount(mask);
        if (!pages_.isEmpty())
        {
            auto& p = pages_.last();
            // 跨搜索分块的匹配可能改变下一组 64 字的起点。
            const int local = begin - p.base;
            if (auto* bits = std::get_if<bitmap>(&p.data); bits && local < 64 * kWords && local % 64 == 0)
            {
                (*bits)[local / 64] = mask;
                count_ += hits;
                return;
            }
            // 局部的高频命中仍可装入当前页，避免因一小段密集对白提前另开位图页。
            int rank = count_ - p.first;
            if (auto* values = std::get_if<positions>(&p.data);
                values && rank + hits <= int(values->size()) && local <= std::numeric_limits<quint16>::max() - 63)
            {
                for (; mask; mask &= mask - 1)
                {
                    (*values)[rank++] = static_cast<quint16>(local + qCountTrailingZeroBits(mask));
                }
                count_ += hits;
                return;
            }
        }
        if (hits > kPositionsPerWord)
        {
            pages_.append(page{begin, count_, bitmap{mask}});
            count_ += hits;
            return;
        }
        for (; mask; mask &= mask - 1)
        {
            append(begin + qCountTrailingZeroBits(mask));
        }
    }

    int operator[](int row) const
    {
        const auto it = std::upper_bound(pages_.begin(), pages_.end(), row, [](int i, const page& p) { return i < p.first; });
        const auto& p = *std::prev(it);
        return p.at(row - p.first);
    }

   private:
    QList<page> pages_;
    int count_ = 0;
};

#endif    // TXTREADER_SEARCH_OFFSETS_H
