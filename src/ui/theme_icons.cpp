#include "theme_icons.h"

#include <QFile>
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

    QSvgRenderer renderer(svg);
    QIcon result;
    for (const int size : {16, 24, 32, 48, 64, 128})
    {
        QPixmap pixmap(size, size);
        pixmap.fill(Qt::transparent);
        QPainter painter(&pixmap);
        renderer.render(&painter);
        painter.end();
        result.addPixmap(pixmap);
    }
    return result;
}
