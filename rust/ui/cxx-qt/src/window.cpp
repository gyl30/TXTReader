#include "reader/src/main.cxx.h"
#include "current_theme.h"
#include "dialogs.h"
#include "qt_text_translator.h"
#include "theme_icons.h"
#include "window_chrome.h"
#include <QtWidgets>
#include <memory>
#include <algorithm>
#include <limits>

static QString string(const rust::String& text) { return QString::fromUtf8(text.data(), static_cast<int>(text.size())); }

class Window final : public QMainWindow
{
    Model& model;
    QToolBar* toolbar = addToolBar("阅读");
    QToolBar* style = nullptr;
    QToolBar* findBar = nullptr;
    QToolBar* footer = nullptr;
    QAction* chapters[2] = {};
    QAction* matches[2] = {};
    QAction* styleToggle = nullptr;
    QAction* mark = nullptr;
    QAction* automatic = nullptr;
    QAction* slower = nullptr;
    QAction* faster = nullptr;
    QAction* previous = nullptr;
    QAction* next = nullptr;
    QAction* remove = nullptr;
    QAction* clear = nullptr;
    QAction* themeAction = nullptr;
    QAction* backgroundAction = nullptr;
    QAction* clearSearch = nullptr;
    QString activeTheme;
    QLineEdit* search = new QLineEdit;
    QSplitter* split = new QSplitter;
    QWidget* sidebar = new QWidget;
    QListWidget* items = new QListWidget;
    QTextEdit* text = new QTextEdit;
    QSlider* progress = new QSlider(Qt::Horizontal);
    QLabel* status = new QLabel;
    QSettings preferences{"TXTReader", "txtreader-cxx-qt"};
    QSystemTrayIcon* tray = nullptr;
    QTimer timer;
    QTimer resize;
    QString current_query;
    quint64 itemsRevision = std::numeric_limits<quint64>::max();
    quint64 bodyRevision = std::numeric_limits<quint64>::max();
    quint64 bookRevision = 0;
    int lastMargin = -1;
    qreal lastHeight = 0;

    void send(Command cmd, int value = 0, const QString& arg = {})
    {
        model.send(cmd, value, arg.toStdString());
        refresh();
    }

    QAction* action(QToolBar* bar, const QString& name, Command cmd, int value = 0)
    {
        return bar->addAction(name, [this, cmd, value] { send(cmd, value); });
    }

    void showFind()
    {
        findBar->show();
        search->setFocus();
        search->selectAll();
    }

    void hideFind()
    {
        findBar->hide();
        text->setFocus();
    }

    void closeFind()
    {
        hideFind();
        search->clear();
        send(Command::Search);
    }

    void choose()
    {
        const auto file = QFileDialog::getOpenFileName(this, "打开小说", {}, "文本 (*.txt);;所有文件 (*)");
        if (!file.isEmpty())
            send(Command::Open, 0, file);
    }

    void rule()
    {
        if (auto rule = prompt_text(this, "章节规则", "匹配章节标题，留空恢复默认", string(model.snapshot(itemsRevision).rule)))
            send(Command::Rule, 0, *rule);
    }

    void chooseFont()
    {
        const int size = text->font().pixelSize();
        auto initial = text->font();
        const qreal points = size * 72.0 / text->logicalDpiY();
        initial.setPointSizeF(points);
        const auto selected = choose_font(this, "选择字体", initial);
        if (!selected)
            return;
        const auto& font = *selected;
        model.family(font.family().toStdString());
        text->setFont(font);
        preferences.setValue("font", font);
        // Qt 的字体对话框以磅为单位。阅读核心统一保存像素字号。
        const int pixels = qRound(font.pointSizeF() * text->logicalDpiY() / 72.0);
        send(Command::FontSize, pixels - size);
    }

    void toggleVisible()
    {
        if (isVisible())
        {
            hide();
            return;
        }
        show();
        raise();
        activateWindow();
    }

    void setupTray()
    {
        if (!QSystemTrayIcon::isSystemTrayAvailable())
            return;
        tray = new QSystemTrayIcon(windowIcon(), this);
        auto* menu = new QMenu(this);
        menu->addAction("显示/隐藏", this, &Window::toggleVisible);
        menu->addAction("退出",
                        [this]
                        {
                            tray->hide();
                            qApp->quit();
                        });
        tray->setContextMenu(menu);
        tray->setToolTip("TXT 小说阅读器");
        connect(tray,
                &QSystemTrayIcon::activated,
                this,
                [this](QSystemTrayIcon::ActivationReason reason)
                {
                    if (reason == QSystemTrayIcon::Trigger || reason == QSystemTrayIcon::DoubleClick)
                        toggleVisible();
                });
        tray->show();
    }

    void closeEvent(QCloseEvent* event) override
    {
        model.flush();
        if (tray && tray->isVisible() && QSystemTrayIcon::isSystemTrayAvailable())
        {
            hide();
            event->ignore();
            return;
        }
        QMainWindow::closeEvent(event);
    }

    void applyTheme(const QString& id)
    {
        if (id == activeTheme)
            return;
        activeTheme = id;
        const auto& theme = find_app_theme(id);
        set_current_theme(theme);
        const auto icon = load_theme_icon(theme_icon::app);
        QApplication::setWindowIcon(icon);
        if (tray)
            tray->setIcon(icon);
        clearSearch->setIcon(load_theme_icon(theme_icon::clear));
        themeAction->setText("主题 · " + theme.name);
        themeAction->setToolTip("当前主题为" + theme.name + "，点击切换");
    }

    void refresh()
    {
        const auto s = model.snapshot(itemsRevision);
        applyTheme(string(s.theme));
        backgroundAction->setEnabled(!s.dynamic);
        setWindowTitle(string(s.title) + " · CXX-Qt");
        if (isFullScreen() != s.fullscreen)
        {
            if (s.fullscreen)
                showFullScreen();
            else
                showNormal();
        }
        toolbar->setVisible(!s.fullscreen);
        style->setVisible(!s.fullscreen && styleToggle->isChecked());
        mark->setText(string(s.mark_label));
        mark->setEnabled(s.loaded);
        automatic->setText(s.scrolling ? "暂停" : "自动滚动");
        automatic->setEnabled(s.loaded);
        for (auto* chapter : chapters) chapter->setEnabled(s.loaded);
        for (auto* match : matches) match->setEnabled(!s.query.empty());
        slower->setVisible(s.scrolling);
        faster->setVisible(s.scrolling);
        const bool paged = s.can_prev_group || s.can_next_group;
        previous->setVisible(paged);
        next->setVisible(paged);
        previous->setEnabled(s.can_prev_group);
        next->setEnabled(s.can_next_group);
        const bool showMarks = s.marks && !remove->isVisible();
        remove->setVisible(s.marks);
        remove->setEnabled(s.marks && s.selected >= 0);
        clear->setVisible(!s.clear_label.empty());
        clear->setText(string(s.clear_label));
        footer->setVisible(paged || s.marks || !s.clear_label.empty());
        sidebar->setVisible(s.sidebar && !s.fullscreen);
        statusBar()->setVisible(!s.fullscreen);
        status->setText(status->fontMetrics().elidedText(string(s.status), Qt::ElideRight, status->width()));
        status->setToolTip(string(s.status));
        progress->setValue(qRound(s.progress * 10000));
        timer.setInterval(s.scrolling || s.busy ? 24 : 100);
        if ((s.scrolling || s.dynamic || s.busy) != timer.isActive())
        {
            if (s.scrolling || s.dynamic || s.busy)
                timer.start();
            else
                timer.stop();
        }
        if (itemsRevision != s.items_revision)
        {
            itemsRevision = s.items_revision;
            items->clear();
            for (const auto& item : s.items)
            {
                const auto label = string(item);
                auto* entry = new QListWidgetItem(label, items);
                entry->setToolTip(label);
            }
        }
        items->setCurrentRow(s.selected);
        if (showMarks && s.selected >= 0 && sidebar->isVisible())
            items->setFocus();
        if (bookRevision != s.book_revision)
        {
            bookRevision = s.book_revision;
            hideFind();
            search->clear();
        }
        if (current_query != string(s.query))
        {
            current_query = string(s.query);
            search->setText(current_query);
        }
        // 应用程序切换 QSS 会重置视口的调色板，正文须单独应用当前纸色。
        const auto paper =
            QString("QTextEdit { background: %1; color: %2; border: none; }").arg(QColor::fromRgb(s.paper).name(), QColor::fromRgb(s.ink).name());
        const bool colorsChanged = text->styleSheet() != paper;
        if (colorsChanged)
            text->setStyleSheet(paper);
        QFont font = text->font();
        font.setFamily(s.family.empty() ? QApplication::font().family() : string(s.family));
        font.setPixelSize(qRound(s.font));
        font.setLetterSpacing(QFont::AbsoluteSpacing, s.letter_spacing);
        text->setFont(font);
        const bool changed = bodyRevision != s.body_revision;
        if (changed)
        {
            bodyRevision = s.body_revision;
            text->setPlainText(string(s.body));
        }
        const int margin = qMax(12, (text->viewport()->width() - qRound(s.width)) / 2);
        const qreal lineHeight = s.spacing * s.font;
        if (changed || lastMargin != margin || lastHeight != lineHeight)
        {
            lastMargin = margin;
            lastHeight = lineHeight;
            auto block = text->textCursor();
            block.select(QTextCursor::Document);
            QTextBlockFormat format;
            format.setLineHeight(lineHeight, QTextBlockFormat::FixedHeight);
            format.setLeftMargin(margin);
            format.setRightMargin(margin);
            block.mergeBlockFormat(format);
        }
        if (s.scrolling || changed)
            text->verticalScrollBar()->setValue(qRound(s.scroll_y));
        if (!changed && !colorsChanged)
            return;
        QList<QTextEdit::ExtraSelection> ranges;
        for (const auto& hit : s.hits)
        {
            QTextEdit::ExtraSelection range;
            range.cursor = text->textCursor();
            range.cursor.setPosition(hit.start);
            range.cursor.setPosition(hit.end, QTextCursor::KeepAnchor);
            range.format.setBackground(QColor::fromRgb(hit.active ? s.match_bg : s.match_tint));
            range.format.setForeground(QColor::fromRgb(hit.active ? s.match_fg : s.ink));
            ranges << range;
        }
        text->setExtraSelections(ranges);
    }

    bool eventFilter(QObject* obj, QEvent* event) override
    {
        if (obj == text->viewport())
        {
            if (event->type() == QEvent::Resize)
                resize.start(35);
            if (event->type() == QEvent::Wheel)
            {
                const auto delta = static_cast<QWheelEvent*>(event)->angleDelta().y();
                if (delta)
                    send(Command::Lines, delta > 0 ? -3 : 3);
                return delta != 0;
            }
        }
        if (event->type() == QEvent::KeyPress && isActiveWindow())
        {
            const auto* key = static_cast<QKeyEvent*>(event);
            if (key->matches(QKeySequence::Open))
            {
                choose();
                return true;
            }
            const bool ctrl = key->modifiers() & Qt::ControlModifier;
            if (ctrl && key->key() == Qt::Key_R)
            {
                rule();
                return true;
            }
            if (findBar->isVisible() && key->key() == Qt::Key_Escape)
            {
                hideFind();
                return true;
            }
            if (key->key() == Qt::Key_Delete && items->hasFocus() && items->isVisible() && remove->isEnabled())
            {
                if (!key->isAutoRepeat() && items->currentRow() == model.snapshot(itemsRevision).selected)
                    send(Command::DeleteMark);
                return true;
            }
            if (search->hasFocus())
                return false;
            if (key->key() == Qt::Key_Slash)
            {
                showFind();
                return true;
            }
            auto name = QKeySequence(key->key()).toString(QKeySequence::PortableText).toLower();
            if (name == "esc")
                name = "escape";
            if (name == "space")
                name = " ";
            if (name == "del")
                name = "delete";
            if (name == "pgup")
                name = "pageup";
            if (name == "pgdown")
                name = "pagedown";
            if (model.key(name.toStdString(), ctrl, key->modifiers() & Qt::ShiftModifier))
            {
                refresh();
                if (name == "'" && items->isVisible() && items->currentRow() >= 0)
                    items->setFocus();
                return true;
            }
        }
        return false;
    }

   public:
    explicit Window(Model& model) : model(model)
    {
        toolbar->addAction("打开", [this] { choose(); });
        action(toolbar, "侧栏", Command::ToggleSidebar);
        chapters[0] = action(toolbar, "上章", Command::Chapter, -1);
        chapters[1] = action(toolbar, "下章", Command::Chapter, 1);
        mark = action(toolbar, "添加书签", Command::Mark);
        auto* spacer = new QWidget;
        spacer->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Preferred);
        toolbar->addWidget(spacer);
        toolbar->addAction("查找", this, &Window::showFind)->setToolTip("搜索全文（/）");
        styleToggle = toolbar->addAction("排版");
        styleToggle->setCheckable(true);
        automatic = action(toolbar, "自动滚动", Command::Auto);
        action(toolbar, "全屏", Command::Fullscreen);
        addToolBarBreak();
        findBar = addToolBar("全文搜索");
        findBar->setMovable(false);
        findBar->hide();
        search->setAccessibleName("全文搜索");
        search->setPlaceholderText("搜索全文    /");
        findBar->addWidget(search);
        const auto find = [this]
        {
            text->setFocus();
            send(Command::Search, 0, search->text());
        };
        connect(search, &QLineEdit::returnPressed, this, find);
        findBar->addAction("查找", find);
        matches[0] = action(findBar, "上一条", Command::Find, -1);
        matches[1] = action(findBar, "下一条", Command::Find, 1);
        clearSearch = findBar->addAction("关闭查找", this, &Window::closeFind);
        addToolBarBreak();
        style = addToolBar("排版");
        connect(styleToggle, &QAction::toggled, style, &QToolBar::setVisible);
        style->addAction("字体", this, &Window::chooseFont);
        action(style, "字号−", Command::FontSize, -1);
        action(style, "字号+", Command::FontSize, 1);
        action(style, "行距−", Command::Spacing, -1);
        action(style, "行距+", Command::Spacing, 1);
        action(style, "字距−", Command::LetterSpacing, -1);
        action(style, "字距+", Command::LetterSpacing, 1);
        action(style, "行宽−", Command::Width, -1);
        action(style, "行宽+", Command::Width, 1);
        themeAction = style->addAction("主题", [this] { send(Command::Theme); });
        backgroundAction = style->addAction("背景", [this] { send(Command::Background); });
        action(style, "动态", Command::Dynamic);
        style->addAction("章节规则", [this] { rule(); });
        split->setObjectName("readingSplitter");
        sidebar->setObjectName("readingSidebar");
        search->setObjectName("searchInput");
        toolbar->setMovable(false);
        style->setMovable(false);
        setCentralWidget(split);
        split->addWidget(sidebar);
        split->addWidget(text);
        split->setStretchFactor(0, 0);
        split->setStretchFactor(1, 1);
        sidebar->setMinimumWidth(212);
        auto* layout = new QVBoxLayout(sidebar);
        auto* tabs = new QToolBar;
        layout->addWidget(tabs);
        action(tabs, "目录", Command::Chapters);
        action(tabs, "书签", Command::Marks);
        action(tabs, "结果", Command::Matches);
        action(tabs, "最近", Command::Recent);
        layout->addWidget(items);
        footer = new QToolBar;
        layout->addWidget(footer);
        previous = action(footer, "上组", Command::ListPage, -1);
        next = action(footer, "下组", Command::ListPage, 1);
        remove = action(footer, "删除书签", Command::DeleteMark);
        clear = action(footer, "清空最近", Command::ClearRecent);
        items->setTextElideMode(Qt::ElideRight);
        items->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        connect(items, &QListWidget::itemClicked, this, [this](QListWidgetItem* item) { send(Command::Item, items->row(item)); });
        auto* activate = new QShortcut(QKeySequence(Qt::Key_Return), items);
        activate->setContext(Qt::WidgetShortcut);
        connect(activate, &QShortcut::activated, this, [this] { send(Command::Item, items->currentRow()); });
        text->setReadOnly(true);
        text->setFont(preferences.value("font", text->font()).value<QFont>());
        text->setContextMenuPolicy(Qt::CustomContextMenu);
        connect(text,
                &QTextEdit::customContextMenuRequested,
                this,
                [this](QPoint pos)
                {
                    std::unique_ptr<QMenu> menu(text->createStandardContextMenu());
                    if (this->model.snapshot(itemsRevision).scrolling)
                        send(Command::Auto);
                    const auto page = this->model.snapshot(itemsRevision);
                    auto cursor = text->cursorForPosition(pos);
                    cursor.movePosition(QTextCursor::StartOfLine);
                    const auto source = string(page.body);
                    const auto start = source.left(cursor.position()).toUtf8().size();
                    cursor.movePosition(QTextCursor::EndOfLine);
                    const auto end = source.left(cursor.position()).toUtf8().size();
                    const bool marked = std::any_of(page.bookmarks.begin(),
                                                    page.bookmarks.end(),
                                                    [=](size_t p) { return p == size_t(start) || (p > size_t(start) && p < size_t(end)); });
                    menu->addSeparator();
                    auto* toggle = menu->addAction(marked ? "取消书签" : "添加书签");
                    toggle->setEnabled(size_t(start) < page.body.size());
                    auto* list = menu->addAction("书签列表");
                    auto* choice = menu->exec(text->viewport()->mapToGlobal(pos));
                    if (choice == toggle)
                    {
                        this->model.mark_at(start, end, page.body_revision);
                        refresh();
                    }
                    else if (choice == list)
                        send(Command::Marks);
                });
        status->setTextFormat(Qt::PlainText);
        status->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);
        statusBar()->addWidget(status, 2);
        auto* pages = new QToolBar;
        slower = action(pages, "减速", Command::Speed, -1);
        faster = action(pages, "加速", Command::Speed, 1);
        action(pages, "上页", Command::Page, -1);
        action(pages, "下页", Command::Page, 1);
        statusBar()->addWidget(pages);
        statusBar()->addWidget(progress, 1);
        progress->setRange(0, 10000);
        connect(progress, &QSlider::sliderMoved, this, [this](int value) { send(Command::Jump, value); });
        connect(&timer, &QTimer::timeout, this, [this] { send(Command::Tick); });
        resize.setSingleShot(true);
        connect(&resize,
                &QTimer::timeout,
                this,
                [this]
                {
                    this->model.resize(text->viewport()->width() - 36, text->viewport()->height() - 16);
                    refresh();
                });
        QMainWindow::setMinimumSize(660, 430);
        QMainWindow::resize(1100, 760);
        split->setSizes({240, 840});
        window_chrome::install(this);
        qApp->installEventFilter(this);
        text->setFocus();
        refresh();
        setupTray();
    }
};

void run_window(Model& model) noexcept
{
    char name[] = "txtreader-cxx-qt";
    char* argv[] = {name, nullptr};
    int argc = 1;
    QApplication app(argc, argv);
    qt_text_translator translator;
    app.installTranslator(&translator);
    app.setStyle("Fusion");
    Window window(model);
    window.show();
    app.exec();
}
