#include "reading_line_cache.h"

#include <QPainter>
#include <QtMath>

bool reading_line_cache::fits(const QSize& viewport, qreal scale) const
{
    // 半像素位置需要两组字形，四分之一像素位置需要四组。更多位置会反复淘汰可见行。
    const int quarters = qRound(scale * 4);
    if (scale * 4 != quarters || quarters % 4 == 0)
    {
        return false;
    }
    const int variants = quarters % 2 == 0 ? 2 : 4;
    return viewport.width() * scale * viewport.height() * scale * variants <= images_.maxCost();
}

static QImage compact_text(const QImage& line, QRgb ink)
{
    QImage mask(line.size(), QImage::Format_Indexed8);
    if (mask.isNull())
    {
        return line;
    }
    mask.setDevicePixelRatio(line.devicePixelRatio());
    QList<QRgb> palette;
    palette.reserve(256);
    for (int alpha = 0; alpha < 256; ++alpha)
    {
        palette.append(qRgba(qRed(ink), qGreen(ink), qBlue(ink), alpha));
    }
    // 只有整行都能由墨色和覆盖率精确还原时才压缩。彩色字形保留原图。
    for (int y = 0; y < line.height(); ++y)
    {
        const auto* pixels = reinterpret_cast<const QRgb*>(line.constScanLine(y));
        auto* coverage = mask.scanLine(y);
        for (int x = 0; x < line.width(); ++x)
        {
            const auto alpha = qAlpha(pixels[x]);
            if (pixels[x] != qPremultiply(palette.at(alpha)))
            {
                return line;
            }
            coverage[x] = alpha;
        }
    }
    mask.setColorTable(palette);
    return mask;
}

void reading_line_cache::draw(QPainter& painter, int chapter, qsizetype paragraph, const QTextLine& line, const QPointF& position)
{
    const auto transform = painter.deviceTransform();
    const auto scale = painter.device()->devicePixelRatioF();
    const auto base = transform.map(position + line.position());
    // 整像素平移可复用字形，小数部分决定抗锯齿边缘。
    const auto padding = qCeil(line.height() * scale / 8);
    const QPoint origin(qFloor(base.x()) - padding, qFloor(base.y()) - padding);
    const auto target = transform.inverted().map(QPointF(origin));
    const key id{chapter, paragraph, line.lineNumber(), scale, base.x() - origin.x(), base.y() - origin.y()};
    if (const auto* image = images_.object(id))
    {
        painter.drawImage(target, *image);
        return;
    }

    const QSize size(qCeil(line.naturalTextWidth() * scale) + 2 * padding, qCeil(line.height() * scale) + 2 * padding);
    if (qint64(size.width()) * size.height() > images_.maxCost() / 4)
    {
        line.draw(&painter, position);
        return;
    }
    QImage raster(size, QImage::Format_ARGB32_Premultiplied);
    if (raster.isNull())
    {
        line.draw(&painter, position);
        return;
    }
    raster.setDevicePixelRatio(scale);
    raster.fill(Qt::transparent);
    QPainter buffer(&raster);
    buffer.setRenderHint(QPainter::TextAntialiasing);
    buffer.setPen(painter.pen());
    buffer.translate(-target);
    line.draw(&buffer, position);
    buffer.end();
    const auto image = compact_text(raster, painter.pen().color().rgb());
    painter.drawImage(target, image);
    images_.insert(id, new QImage(image), image.sizeInBytes());
}
