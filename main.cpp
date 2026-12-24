#include <QApplication>
#include <QPixmap>
#include <QPainter>
#include <QFont>
#include <QIcon>
#include <QString>
#include <QDir>
#include <QFile>
#include <QStandardPaths>
#include <string>
#include <boost/locale.hpp>
#include "log.h"
#include "scoped_exit.h"
#include "app_controller.h"
#include "src/ui/qt_text_translator.h"

static QIcon emoji_to_icon(const QString& emoji, int size)
{
    QPixmap pixmap(size, size);
    pixmap.fill(Qt::transparent);
    QPainter painter(&pixmap);
    auto font = QApplication::font();
    font.setPointSizeF(size * 0.6);
    painter.setFont(font);
    painter.setPen(Qt::black);
    painter.drawText(pixmap.rect(), Qt::AlignCenter, emoji);
    painter.end();
    return pixmap;
}

static std::string log_file_path()
{
    const QDir dir(QStandardPaths::writableLocation(QStandardPaths::AppLocalDataLocation));
    dir.mkpath(".");
    return QFile::encodeName(dir.filePath("TXTReader.log")).toStdString();
}

int main(int argc, char* argv[])
{
    QCoreApplication::setApplicationName("TXTReader");
    init_log(log_file_path());
    DEFER(shutdown_log());
    boost::locale::generator gen;
    std::locale::global(gen(""));
    QApplication a(argc, argv);
    QApplication::setStyle("Fusion");    // 系统原生样式不完全遵循调色板，夜间主题需要它
    qt_text_translator translator;
    QCoreApplication::installTranslator(&translator);
    QApplication::setQuitOnLastWindowClosed(false);
    QApplication::setWindowIcon(emoji_to_icon("📖", 64));
    app_controller controller;
    controller.run();
    return QApplication::exec();
}
