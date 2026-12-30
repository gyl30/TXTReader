#ifndef TXTREADER_SEARCH_OFFSETS_H
#define TXTREADER_SEARCH_OFFSETS_H

#include <QList>
#include <algorithm>
#include <utility>

class search_offsets
{
   public:
    bool isEmpty() const { return first_.isEmpty(); }
    int size() const { return static_cast<int>(first_.size() + chunks_.size() * kChunkSize + low_.size()); }

    void append(int offset)
    {
        if (first_.size() < kDirectCount)
        {
            first_.append(offset);
            return;
        }

        if (first_row_.size() <= (offset >> 16) || low_.size() % kPageSize == 0)
        {
            update_index(offset >> 16);
        }
        low_.append(static_cast<quint16>(offset));
    }

    int operator[](int row) const
    {
        if (row < kDirectCount)
        {
            return first_[row];
        }

        const int index = row - kDirectCount;
        const int page = index / kPageSize;
        const auto begin = first_row_.begin() + page_high_[page] + 1;
        const auto end = page + 1 < page_high_.size() ? first_row_.begin() + page_high_[page + 1] + 1 : first_row_.end();
        const int high = static_cast<int>(std::upper_bound(begin, end, row) - first_row_.begin()) - 1;
        const int chunk = index / kChunkSize;
        const auto& values = chunk < chunks_.size() ? chunks_[chunk] : low_;
        return (high << 16) | values[index % kChunkSize];
    }

   private:
    // 新命中进入新的区间或新的一页时才需要更新索引，不内联以免拖慢逐个追加。
    Q_NEVER_INLINE void update_index(int high)
    {
        while (first_row_.size() <= high)
        {
            first_row_.append(size());
        }
        if (low_.size() % kPageSize == 0)
        {
            page_high_.append(static_cast<quint16>(high));
            if (low_.size() == kChunkSize)
            {
                chunks_.append(std::move(low_));
                low_.reserve(kChunkSize);
            }
        }
    }

    static constexpr int kDirectCount = 4096;
    static constexpr int kPageSize = 1024;
    static constexpr int kChunkSize = 32 * kPageSize;
    QList<int> first_;
    // 后续命中只存低 16 位。按原文每 65536 个位置记录首个结果行，空区间共用下一行。
    QList<int> first_row_;
    QList<QList<quint16>> chunks_;
    QList<quint16> low_;
    // 每页首个命中的高 16 位，取值时只需在相邻两页的高位之间查找。
    QList<quint16> page_high_;
};

#endif    // TXTREADER_SEARCH_OFFSETS_H
