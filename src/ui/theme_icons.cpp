#include "theme_icons.h"

#include <algorithm>
#include <array>
#include <QApplication>
#include <QCache>
#include <QCoreApplication>
#include <QFile>
#include <QHash>
#include <QIconEngine>
#include <QPainter>
#include <QPixmap>
#include <QStyle>
#include <QStyleOption>
#include <QSvgRenderer>

#include "../../log.h"
#include "current_theme.h"

static QString file_name(theme_icon icon)
{
    switch (icon)
    {
        case theme_icon::app:
            return "app";
        case theme_icon::warning:
            return "warning";
        case theme_icon::clear:
            return "clear";
    }
    return {};
}

static constexpr std::array icon_sizes = {16, 18, 24, 32, 36, 48, 64, 128};

static QPixmap render_svg(QSvgRenderer& renderer, int size)
{
    QPixmap pixmap(size, size);
    pixmap.fill(Qt::transparent);
    QPainter painter(&pixmap);
    renderer.render(&painter);
    painter.end();
    return pixmap;
}

QIcon load_theme_icon(theme_icon icon)
{
    const app_theme& theme = current_theme();
    const QString path = QString(":/themes/icons/%1/%2.svg").arg(theme.icon_set, file_name(icon));
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly))
    {
        LOG_ERROR("open icon {} failed: {}", path.toStdString(), file.errorString().toStdString());
        return {};
    }
    // 单色图标用占位符表示颜色，亮色和暗色主题共用一套
    QByteArray svg = file.readAll();
    svg.replace("@accent", theme.accent.name().toLatin1());
    svg.replace("@on_accent", theme.accent_text.name().toLatin1());
    svg.replace("@muted", theme.muted_text.name().toLatin1());

    // QPixmapCache 以图标的 cacheKey 为键，每次新建图标都会留下一份不再命中的位图，因此复用内容相同的图标。
    // 内容只由内置主题决定，数量有上限。位图必须先于 QApplication 销毁。
    static QHash<QByteArray, QIcon> icons;
    if (icons.isEmpty())
    {
        qAddPostRoutine([] { icons.clear(); });
    }
    QIcon& result = icons[svg];
    if (result.isNull())
    {
        QSvgRenderer renderer(svg);
        for (const int size : icon_sizes)
        {
            result.addPixmap(render_svg(renderer, size));
        }
    }
    return result;
}

// 工具栏通常只用一个尺寸。按需生成普通位图，禁用等效果交给当前样式，
// 避免调色板每次变化都在 Qt 的全局缓存中留下一套失效的位图。
class toolbar_icon_engine final : public QIconEngine
{
   public:
    toolbar_icon_engine(const QByteArray& normal, const QByteArray& checked) : normal_(normal), checked_(checked) {}

    QIconEngine* clone() const override { return new toolbar_icon_engine(normal_, checked_); }

    QSize actualSize(const QSize& size, QIcon::Mode, QIcon::State) override
    {
        const int side = std::min({size.width(), size.height(), icon_sizes.back()});
        return {side, side};
    }

    QPixmap pixmap(const QSize& size, QIcon::Mode mode, QIcon::State state) override
    {
        if (size.isEmpty())
        {
            return {};
        }
        const auto base = source(size, state);
        if (mode == QIcon::Normal)
        {
            return base;
        }
        QStyleOption option;
        const auto styled = QApplication::style()->generatedIconPixmap(mode, base, &option);
        return styled.isNull() ? base : styled;
    }

    void paint(QPainter* painter, const QRect& rect, QIcon::Mode mode, QIcon::State state) override
    {
        painter->drawPixmap(rect, pixmap(rect.size() * painter->device()->devicePixelRatioF(), mode, state));
    }

   private:
    QPixmap source(const QSize& size, QIcon::State state)
    {
        // 与 Qt 的位图选择一致，优先选择面积足够的最小规格。
        const auto area = qint64(size.width()) * size.height();
        const auto it = std::find_if(icon_sizes.begin(), icon_sizes.end(), [area](int side) { return side * side >= area; });
        const int pixels = it == icon_sizes.end() ? icon_sizes.back() : *it;
        const bool checked = state == QIcon::On && !checked_.isEmpty();
        const int side = std::min({size.width(), size.height(), pixels});
        const cache_key key{{pixels, side}, checked};
        if (const auto* cached = sources_.object(key))
        {
            return *cached;
        }

        QSvgRenderer renderer(checked ? checked_ : normal_);
        auto pixmap = render_svg(renderer, pixels);
        if (pixels != side)
        {
            pixmap = pixmap.scaled(side, side, Qt::IgnoreAspectRatio, Qt::SmoothTransformation);
        }
        // 常用尺寸保留八张。高倍缩放时按实际像素折算，限制每个图标占用的空间。
        constexpr int pixels_per_slot = 64 * 64;
        const int cost = (side * side + pixels_per_slot - 1) / pixels_per_slot;
        sources_.insert(key, new QPixmap(pixmap), cost);
        return pixmap;
    }

    QByteArray normal_;
    QByteArray checked_;
    using cache_key = QPair<QPair<int, int>, bool>;
    QCache<cache_key, QPixmap> sources_{8};
};

QIcon load_toolbar_icon(const QString& name, const QString& checked_name, const QColor& color)
{
    // 系统调色板也可能改变，限制缓存条数，避免长时间运行时积累任意颜色。
    using icon_key = QPair<QPair<QString, QString>, QRgb>;
    static QCache<icon_key, QIcon> icons(128);
    if (icons.isEmpty())
    {
        qAddPostRoutine([] { icons.clear(); });
    }
    const icon_key key{{name, checked_name}, color.rgb()};
    if (const auto* icon = icons.object(key))
    {
        return *icon;
    }

    const auto read_svg = [&](const QString& file_name) -> QByteArray
    {
        QFile file(QString(":/themes/icons/toolbar/%1.svg").arg(file_name));
        if (!file.open(QIODevice::ReadOnly))
        {
            LOG_ERROR("open toolbar icon {} failed", file.fileName().toStdString());
            return {};
        }
        QByteArray svg = file.readAll();
        svg.replace("currentColor", color.name().toLatin1());
        return svg;
    };
    const auto normal = read_svg(name);
    if (normal.isEmpty())
    {
        return {};
    }
    QIcon result(new toolbar_icon_engine(normal, checked_name.isEmpty() ? QByteArray() : read_svg(checked_name)));
    icons.insert(key, new QIcon(result));
    return result;
}
