#include "current_theme.h"

#include <QApplication>
#include <QFile>

#include "../../log.h"

// 资源编译在静态库里，不主动初始化会被链接器丢弃。该宏不能放在命名空间内。
static void init_theme_resources() { Q_INIT_RESOURCE(themes); }

static QString translucent(const QColor& color, qreal opacity)
{
    return QString("rgba(%1, %2, %3, %4)").arg(color.red()).arg(color.green()).arg(color.blue()).arg(qRound(opacity * 255));
}

static QString load_extra_style_sheet(const QString& path)
{
    if (path.isEmpty())
    {
        return {};
    }
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly))
    {
        LOG_ERROR("open style sheet {} failed: {}", path.toStdString(), file.errorString().toStdString());
        return {};
    }
    return QString::fromUtf8(file.readAll());
}

static QString apply_theme_colors(QString sheet, const app_theme& theme)
{
    sheet.replace("@text", theme.text.name());
    sheet.replace("@muted", theme.muted_text.name());
    sheet.replace("@accent", theme.accent.name());
    sheet.replace("@on_accent", theme.accent_text.name());
    sheet.replace("@hover", translucent(theme.text, 0.07));
    sheet.replace("@selected", translucent(theme.accent, 0.20));
    sheet.replace("@line", translucent(theme.text, 0.22));
    sheet.replace("@chrome", translucent(theme.text, 0.05));    // 正文以外的区域略深一点
    return sheet;
}

QString window_bars_style_sheet(const app_theme& theme)
{
    return apply_theme_colors(R"(
        #titleBar { background: @chrome; border: none; }
        #windowTitle { color: @text; }
        #titleBar QToolButton { color: @text; background: transparent; border: none; border-radius: 0; }
        #titleBar QToolButton:hover { background: @hover; }
        #titleBar QToolButton:pressed { background: @selected; }
        #titleBar QToolButton#windowClose:hover { background: #C42B1C; }
        #titleBar QToolButton#windowClose:pressed { background: #A32318; }

        QToolBar { background: transparent; border: none; border-bottom: 1px solid transparent; padding: 0 6px; spacing: 0; }
        QToolBar::separator { background: @line; width: 1px; margin: 6px 4px; }
        QToolBar > QToolButton { background: transparent; border: 1px solid transparent; border-radius: 3px; padding: 3px 0; }
        QToolBar > QToolButton:hover { background: @hover; }
        QToolBar > QToolButton::menu-indicator { image: none; }
        #readingSidebar #searchResultList::item { padding-top: 5px; padding-bottom: 5px; }
        #readingSplitter::handle { background: @line; }
        #readingSplitter::handle:hover, #readingSplitter::handle:pressed { background: @accent; }
        #searchFeedback {
            color: @text; background: palette(base); border: 1px solid @line;
            border-radius: 4px; padding: 4px 8px; margin: 0 12px 12px 0;
        }
        #searchInput { margin: 2px 4px; padding: 0 6px; }
    )", theme);
}

static QString build_style_sheet(const app_theme& theme)
{
    QString sheet = R"(
        QStatusBar, #readingSidebar { background: @chrome; border: none; }
        #readingSidebar QAbstractItemView { background: transparent; border: none; }
        #sidebarTabs::tab { color: @muted; background: transparent; border: none; border-bottom: 2px solid transparent; padding: 6px 0; }
        #sidebarTabs::tab:hover { color: @text; background: @hover; }
        #sidebarTabs::tab:selected { color: @text; border-bottom-color: @accent; }
        QToolBar { background: @chrome; border-bottom-color: @line; }
        QStatusBar { border-top: 1px solid @line; }
        QStatusBar::item { border: none; }
        QStatusBar QLabel { color: @muted; border: 1px solid transparent; padding: 3px 6px; }
        #statusSearch, #statusProgress { border-left-color: @line; padding-left: 10px; }
        #statusSearch { padding-right: 10px; }
        QToolBar > QToolButton { color: @text; }
        QToolBar > QToolButton:focus { border-color: @accent; }
        QToolBar > QToolButton:disabled { color: @muted; }

        #novelView, #welcomeRecentList { background: transparent; border: none; }
        #readingSidebar QAbstractItemView::item, #welcomeRecentList::item { color: @text; padding: 6px; border-left: 3px solid transparent; }
        #readingSidebar QAbstractItemView::item:hover, #welcomeRecentList::item:hover { background: @hover; }
        #readingSidebar QAbstractItemView::item:selected, #welcomeRecentList::item:selected { background: @selected; border-left-color: @accent; }

        QScrollBar { background: transparent; margin: 0; }
        QScrollBar:vertical { width: 10px; }
        QScrollBar:horizontal { height: 10px; }
        QScrollBar::handle { background: @line; border-radius: 3px; margin: 2px; }
        QScrollBar::handle:hover { background: @muted; }
        QScrollBar::handle:vertical { min-height: 60px; }
        QScrollBar::handle:horizontal { min-width: 60px; }
        QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0; }
        QScrollBar::add-line:horizontal, QScrollBar::sub-line:horizontal { width: 0; }
        QScrollBar::add-page, QScrollBar::sub-page { background: transparent; }

        QLineEdit { color: @text; background: @hover; border: 1px solid @line; border-radius: 4px; padding: 3px 6px; }
        QLineEdit:focus { border-color: @accent; }
        QPushButton { color: @text; background: @hover; border: 1px solid @line; border-radius: 4px; padding: 5px 18px; }
        QPushButton:hover { background: @selected; }
        QPushButton:focus { border-color: @accent; }
        QPushButton:disabled { color: @muted; background: transparent; }
        QMenu { color: @text; background: palette(base); border: 1px solid @line; padding: 4px; }
        QMenu::item { padding: 5px 24px; border-radius: 3px; }
        QMenu::item:selected { background: @selected; }
        QMenu::item:disabled { color: @muted; background: transparent; }
        QMenu::separator { background: @line; height: 1px; margin: 4px; }
        QToolTip { color: @text; background: palette(base); border: 1px solid @muted; padding: 3px; }

        #welcomeTitle { font-size: 24pt; font-weight: bold; }
        #welcomeRecentTitle { font-weight: bold; }
        #welcomeOpenButton { color: @on_accent; background: @accent; border: 2px solid transparent; border-radius: 4px; padding: 8px 20px; }
        #welcomeOpenButton:hover, #welcomeOpenButton:focus { border-color: @text; }
    )";
    return window_bars_style_sheet(theme) + apply_theme_colors(sheet, theme) + load_extra_style_sheet(theme.extra_style_sheet);
}

static app_theme& stored_theme()
{
    static app_theme theme = app_themes().first();
    return theme;
}

void set_current_theme(const app_theme& theme, theme_style_scope scope)
{
    init_theme_resources();
    stored_theme() = theme;
    if (scope == theme_style_scope::application)
    {
        QApplication::setPalette(theme.palette());
    }
    // 每次更换应用样式表都会重新处理所有控件，因此只设置一次最终值。
    qApp->setStyleSheet(scope == theme_style_scope::application ? build_style_sheet(theme) : QString());
}

const app_theme& current_theme() { return stored_theme(); }
