#include "theme_icons.h"

#include <QCoreApplication>
#include <QFile>
#include <QHash>
#include <QPainter>
#include <QPixmap>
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

static void add_svg(QIcon& result, const QByteArray& svg, QIcon::State state)
{
    QSvgRenderer renderer(svg);
    for (const int size : {16, 18, 24, 32, 36, 48, 64, 128})
    {
        QPixmap pixmap(size, size);
        pixmap.fill(Qt::transparent);
        QPainter painter(&pixmap);
        renderer.render(&painter);
        painter.end();
        result.addPixmap(pixmap, QIcon::Normal, state);
    }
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
        add_svg(result, svg, QIcon::Off);
    }
    return result;
}

QIcon load_toolbar_icon(const QString& name, const QString& checked_name, const QColor& color)
{
    QIcon result;
    const auto add = [&](const QString& file_name, QIcon::State state)
    {
        QFile file(QString(":/themes/icons/toolbar/%1.svg").arg(file_name));
        if (!file.open(QIODevice::ReadOnly))
        {
            LOG_ERROR("open toolbar icon {} failed", file.fileName().toStdString());
            return;
        }
        QByteArray svg = file.readAll();
        svg.replace("currentColor", color.name().toLatin1());
        add_svg(result, svg, state);
    };
    add(name, QIcon::Off);
    if (!checked_name.isEmpty())
    {
        add(checked_name, QIcon::On);
    }
    return result;
}
