#ifndef TXTREADER_READING_LINE_CACHE_H
#define TXTREADER_READING_LINE_CACHE_H

#include <QCache>
#include <QImage>
#include <QTextLayout>
#include <tuple>

struct paragraph_layout;

class reading_line_cache
{
   public:
    void clear() { images_.clear(); }
    [[nodiscard]] bool fits(const QSize& viewport, qreal scale) const { return fits(viewport, scale, 1); }
    [[nodiscard]] bool fits_highlights(const QSize& viewport, qreal scale, qreal line_spacing) const;
    void draw(QPainter& painter,
              int chapter,
              const paragraph_layout& paragraph,
              int line_number,
              const QPointF& position,
              const QList<QTextLayout::FormatRange>& formats,
              const QColor& paper);

   private:
    struct key
    {
        int chapter;
        qsizetype paragraph;
        int line;
        qreal scale;
        qreal x;
        qreal y;

        bool operator==(const key& other) const
        {
            return std::tie(chapter, paragraph, line, scale, x, y) ==
                   std::tie(other.chapter, other.paragraph, other.line, other.scale, other.x, other.y);
        }

        friend size_t qHash(const key& k, size_t seed = 0) { return qHashMulti(seed, k.chapter, k.paragraph, k.line, k.scale, k.x, k.y); }
    };

    [[nodiscard]] bool fits(const QSize& viewport, qreal scale, qreal bytes_per_pixel) const;
    QCache<key, QImage> images_{8 * 1024 * 1024};
};

#endif    // TXTREADER_READING_LINE_CACHE_H
