#ifndef TXTREADER_SEARCH_OFFSETS_H
#define TXTREADER_SEARCH_OFFSETS_H

#include <QList>
#include <algorithm>

class search_offsets
{
   public:
    bool isEmpty() const { return first_.isEmpty(); }
    int size() const { return static_cast<int>(first_.size() + low_.size()); }

    void append(int offset)
    {
        if (first_.size() < kDirectCount)
        {
            first_.append(offset);
            return;
        }

        while (first_row_.size() <= (offset >> 16))
        {
            first_row_.append(size());
        }
        low_.append(static_cast<quint16>(offset));
    }

    int operator[](int row) const
    {
        if (row < kDirectCount)
        {
            return first_[row];
        }

        const auto next = std::upper_bound(first_row_.begin(), first_row_.end(), row);
        const int high = static_cast<int>(next - first_row_.begin()) - 1;
        return (high << 16) | low_[row - kDirectCount];
    }

   private:
    static constexpr int kDirectCount = 4096;
    QList<int> first_;
    // 后续命中只存低 16 位。按原文每 65536 个位置记录首个结果行，空区间共用下一行。
    QList<int> first_row_;
    QList<quint16> low_;
};

#endif    // TXTREADER_SEARCH_OFFSETS_H
