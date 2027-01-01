#include "reading_line_cache.h"
#include "reading_layout.h"

#include <QPainter>
#include <QtMath>
#include <algorithm>

static constexpr qreal kLinePadding = 1.0 / 8;
bool reading_line_cache::fits_highlights(const QSize& viewport, qreal scale, qreal line_spacing) const
{
    // 高亮行包含纸色，上下留白不能盖住相邻行。彩色位图按每像素四字节估算。
    constexpr auto padded_height = 1 + 2 * kLinePadding;
    return line_spacing >= padded_height && fits(viewport, scale, 4 * padded_height / line_spacing);
}

bool reading_line_cache::fits(const QSize& viewport, qreal scale, qreal bytes_per_pixel) const
{
    // 半像素位置需要两组字形，四分之一像素位置需要四组。更多位置会反复淘汰可见行。
    const int quarters = qRound(scale * 4);
    if (scale * 4 != quarters || quarters % 4 == 0)
    {
        return false;
    }
    const int variants = quarters % 2 == 0 ? 2 : 4;
    return viewport.width() * scale * viewport.height() * scale * variants * bytes_per_pixel <= images_.maxCost();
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

void reading_line_cache::draw(QPainter& painter,
                              int chapter,
                              const paragraph_layout& paragraph,
                              int line_number,
                              const QPointF& position,
                              const QList<QTextLayout::FormatRange>& formats,
                              const QColor& paper)
{
    const auto line = paragraph.text_layout->lineAt(line_number);
    const auto transform = painter.deviceTransform();
    const auto scale = painter.device()->devicePixelRatioF();
    const auto base = transform.map(position + line.position());
    // 整像素平移可复用字形，小数部分决定抗锯齿边缘。
    const auto padding = qCeil(line.height() * scale * kLinePadding);
    const QPoint origin(qFloor(base.x()) - padding, qFloor(base.y()) - padding);
    const auto target = transform.inverted().map(QPointF(origin));
    const key id{chapter, paragraph.source_offset, line.lineNumber(), scale, base.x() - origin.x(), base.y() - origin.y()};
    if (const auto* image = images_.object(id))
    {
        painter.drawImage(target, *image);
        return;
    }

    const bool highlighted = std::any_of(
        formats.cbegin(),
        formats.cend(),
        [&](const auto& range) { return range.start < line.textStart() + line.textLength() && range.start + range.length > line.textStart(); });
    const auto draw_line = [&](QPainter& output)
    {
        if (!highlighted)
        {
            line.draw(&output, position);
            return;
        }
        const auto clip = line.rect().translated(position).adjusted(-1, -1, 1, 1);
        paragraph.text_layout->draw(&output, position, formats, clip);
    };
    const QSize size(qCeil(line.naturalTextWidth() * scale) + 2 * padding, qCeil(line.height() * scale) + 2 * padding);
    if (qint64(size.width()) * size.height() > images_.maxCost() / 4)
    {
        draw_line(painter);
        return;
    }
    QImage raster(size, QImage::Format_ARGB32_Premultiplied);
    if (raster.isNull())
    {
        draw_line(painter);
        return;
    }
    raster.setDevicePixelRatio(scale);
    raster.fill(highlighted ? paper : QColor(Qt::transparent));
    QPainter buffer(&raster);
    buffer.setRenderHint(QPainter::TextAntialiasing);
    buffer.setPen(painter.pen());
    buffer.translate(-target);
    draw_line(buffer);
    buffer.end();
    const auto image = highlighted ? raster : compact_text(raster, painter.pen().color().rgb());
    painter.drawImage(target, image);
    images_.insert(id, new QImage(image), image.sizeInBytes());
}
