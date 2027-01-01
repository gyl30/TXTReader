#include "reader_appearance.h"

#include <QApplication>
#include <QStyle>
#include <QWidget>

#include "current_theme.h"
#include "reading_background.h"

static const QString classic_style = QStringLiteral(R"(
        QSplitter, QAbstractItemView, QStatusBar, QScrollArea, #novelView {
            background: transparent; border: none;
        }
        QStatusBar { padding: 0; margin: 0; }
        QStatusBar::item { border: none; }
        QToolBar > QToolButton:focus { border-color: palette(highlight); }
        #searchInput { border: 1px solid transparent; background: rgba(0, 0, 0, 0.05); color: palette(text); }
        #searchInput:hover { background: rgba(128, 128, 128, 0.12); }
        #searchInput:focus { background: palette(base); border-bottom-color: palette(highlight); }
        #chapterList QScrollBar:vertical { background: transparent; width: 10px; margin: 0; }
        #chapterList QScrollBar::handle:vertical { background: rgba(120,120,120,120); border-radius: 5px; min-height: 60px; }
        #chapterList QScrollBar::handle:vertical:hover { background: rgba(80,80,80,180); }
        #chapterList QScrollBar::add-line:vertical, #chapterList QScrollBar::sub-line:vertical { height: 0; }
        #chapterList QScrollBar::add-page:vertical, #chapterList QScrollBar::sub-page:vertical { background: transparent; }
    )");

void apply_reader_theme(QWidget* window, const app_theme& theme)
{
    window->setStyleSheet({});
    window->setPalette({});
    // 经典阅读区沿用系统控件，窗口样式由 apply_reader_paper 按纸色设置。
    set_current_theme(theme, theme.id == "light" ? theme_style_scope::window : theme_style_scope::application);
}

void apply_reader_paper(QWidget* window, const reading_background& paper)
{
    if (current_theme().id != "light")
    {
        return;
    }

    // 纸色贯穿整个窗口。Qt 样式表中的 palette() 由应用调色板解析，
    // 只在深浅模式切换时更新它，动态渐变只刷新窗口底色。
    static const QString dark_id = QStringLiteral("dark");
    const bool dark = paper.is_dark();
    const auto& theme = dark ? find_app_theme(dark_id) : current_theme();
    QPalette colors = dark ? theme.palette() : window->style()->standardPalette();
    colors.setColor(QPalette::Window, theme.window);
    if (window->styleSheet().isEmpty() || QApplication::palette().color(QPalette::Text) != colors.color(QPalette::Text))
    {
        window->setStyleSheet({});
        QApplication::setPalette(colors);
        window->setStyleSheet(window_bars_style_sheet(theme) + classic_style);
        window->ensurePolished();    // 先完成主题初始化，避免首次显示时覆盖纸色。
    }
    colors.setColor(QPalette::Window, paper.color);
    window->setPalette(colors);
}
