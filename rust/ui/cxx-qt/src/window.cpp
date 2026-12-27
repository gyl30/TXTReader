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
    QToolBar* findBar = nullptr;
    QToolBar* footer = nullptr;
    QAction* chapters[2] = {};
    QAction* matches[2] = {};
    QStackedWidget* pages = new QStackedWidget;
    QTabBar* tabs = new QTabBar;
    QListWidget* recent = new QListWidget;
    QLabel* recentTitle = new QLabel("最近阅读");
    QAction* mark = nullptr;
    QAction* automatic = nullptr;
    QAction* slower = nullptr;
    QAction* faster = nullptr;
    QAction* previous = nullptr;
    QAction* next = nullptr;
    QAction* remove = nullptr;
    QAction* themeAction = nullptr;
    QAction* backgroundAction = nullptr;
    QAction* clearSearch = nullptr;
    QAction* searchAction = nullptr;
    QAction* toggleSidebar = nullptr;
    QString activeTheme;
    QLineEdit* search = new QLineEdit;
    QSplitter* split = new QSplitter;
    QWidget* sidebar = new QWidget;
    QListWidget* items = new QListWidget;
    QLabel* emptyHint = new QLabel;
    QTextEdit* text = new QTextEdit;
    QSlider* progress = new QSlider(Qt::Horizontal);
    QLabel* status = new QLabel;
    QLabel* searchStatus = new QLabel;
    QLabel* progressStatus = new QLabel;
    QSettings preferences{"TXTReader", "txtreader-cxx-qt"};
    QSystemTrayIcon* tray = nullptr;
    QTimer trayWatch;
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

    template <typename Container>
    QAction* action(Container* bar, const QString& name, Command cmd, int value = 0)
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

    void hideToTray()
    {
        hide();
        trayWatch.start(1000);
    }

    void toggleVisible()
    {
        if (isVisible())
        {
            hideToTray();
            return;
        }
        trayWatch.stop();
        show();
        raise();
        activateWindow();
    }

    void setupTray()
    {
        if (!QSystemTrayIcon::isSystemTrayAvailable())
            return;
        connect(&trayWatch, &QTimer::timeout, this, [this]
        {
            if (isVisible())
                trayWatch.stop();
            else if (!QSystemTrayIcon::isSystemTrayAvailable())
                toggleVisible();
        });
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
            hideToTray();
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

    QMenu* menu(const QString& title)
    {
        auto* button = toolbar->addAction(title);
        auto* choices = new QMenu(this);
        button->setMenu(choices);
        static_cast<QToolButton*>(toolbar->widgetForAction(button))->setPopupMode(QToolButton::InstantPopup);
        return choices;
    }

    void populateRecent(QMenu* recents)
    {
        recents->clear();
        const auto names = model.recent();
        if (names.empty())
        {
            recents->addAction("暂无最近阅读")->setEnabled(false);
            return;
        }
        for (size_t i = 0; i < names.size(); ++i)
            recents->addAction(string(names[i]).replace("&", "&&"),
                               [this, i]
                               {
                                   model.open_recent(i);
                                   refresh();
                               });
        recents->addSeparator();
        recents->addAction(
            "清空最近阅读",
            [this]
            {
                const auto question = QString("清空全部 %1 条阅读记录？").arg(model.recent().size());
                if (QMessageBox::question(this, "清空最近阅读", question, QMessageBox::Yes | QMessageBox::No, QMessageBox::No) == QMessageBox::Yes)
                    send(Command::ClearRecent);
            });
    }

    void setupWelcome()
    {
        auto* welcome = new QWidget;
        auto* content = new QWidget;
        content->setMaximumWidth(440);
        auto* column = new QVBoxLayout(content);
        column->setSpacing(12);
        auto* title = new QLabel("开始阅读");
        title->setObjectName("welcomeTitle");
        auto* open = new QPushButton("打开文件");
        open->setObjectName("welcomeOpenButton");
        open->setToolTip("Ctrl+O");
        recentTitle->setObjectName("welcomeRecentTitle");
        recent->setObjectName("welcomeRecentList");
        recent->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        column->addStretch(1);
        column->addWidget(title);
        column->addWidget(new QLabel("选择一本 txt 小说，或者把文件拖进窗口。"));
        column->addWidget(open, 0, Qt::AlignLeft);
        column->addSpacing(24);
        column->addWidget(recentTitle);
        column->addWidget(recent, 4);
        column->addStretch(1);
        auto* row = new QHBoxLayout(welcome);
        row->addStretch(1);
        row->addWidget(content, 100);
        row->addStretch(1);
        pages->addWidget(welcome);
        connect(open, &QPushButton::clicked, this, &Window::choose);
        const auto read = [this](QListWidgetItem* item)
        {
            model.open_recent(recent->row(item));
            refresh();
        };
        connect(recent, &QListWidget::itemClicked, this, read);
        connect(recent, &QListWidget::itemActivated, this, read);
    }

    void dragEnterEvent(QDragEnterEvent* event) override
    {
        if (event->mimeData()->urls().value(0).isLocalFile())
            event->acceptProposedAction();
    }

    void dropEvent(QDropEvent* event) override
    {
        const auto file = event->mimeData()->urls().value(0).toLocalFile();
        if (!file.isEmpty())
        {
            send(Command::DropFile, 0, file);
            event->acceptProposedAction();
        }
    }

    void reportVisible(const Snapshot& s)
    {
        if (!s.loaded || s.body.empty() || text->viewport()->height() < 1)
            return;
        if (s.scroll_y == 0)
        {
            for (const auto& hit : s.hits)
            {
                if (hit.active)
                {
                    QTextCursor match(text->document());
                    match.setPosition(hit.start);
                    model.match_line(s.body_revision, text->cursorRect(match).top(), text->viewport()->height());
                    break;
                }
            }
        }
        auto cursor = QTextCursor(text->document());
        while (cursor.movePosition(QTextCursor::Down))
        {
            cursor.movePosition(QTextCursor::StartOfLine);
            if (text->cursorRect(cursor).bottom() >= text->viewport()->height())
            {
                model.visible(s.body_revision, string(s.body).left(cursor.position()).toUtf8().size());
                return;
            }
        }
        model.visible(s.body_revision, s.body.size());
    }

    void refresh()
    {
        const auto s = model.snapshot(itemsRevision);
        applyTheme(string(s.theme));
        backgroundAction->setEnabled(!s.dynamic);
        setWindowTitle(string(s.title) + " · CXX-Qt");
        if (isFullScreen() != s.fullscreen)
        {
            hideFind();
            if (s.fullscreen)
                showFullScreen();
            else
                showNormal();
        }
        toolbar->setVisible(!s.fullscreen);
        pages->setCurrentIndex(s.loaded ? 1 : 0);
        if (s.tab >= 0)
        {
            QSignalBlocker block(tabs);
            tabs->setCurrentIndex(s.tab);
        }
        mark->setToolTip(string(s.mark_label) + "（M）");
        mark->setEnabled(s.loaded);
        searchAction->setEnabled(s.loaded);
        toggleSidebar->setEnabled(s.loaded);
        automatic->setText(s.scrolling ? "暂停" : "滚动");
        automatic->setEnabled(s.loaded);
        for (auto* chapter : chapters) chapter->setEnabled(s.loaded);
        for (auto* match : matches) match->setEnabled(s.has_matches);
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
        footer->setVisible(paged || s.marks);
        sidebar->setVisible(s.sidebar);
        statusBar()->setVisible(!s.fullscreen && (s.loaded || !s.status.empty()));
        status->setText(status->fontMetrics().elidedText(string(s.chapter_label), Qt::ElideRight, status->width()));
        status->setToolTip(string(s.status));
        searchStatus->setVisible(!s.search_label.empty());
        searchStatus->setText(string(s.search_label));
        progressStatus->setText(string(s.progress_label));
        progress->setValue(qRound(s.progress * 10000));
        if (itemsRevision != s.items_revision)
        {
            itemsRevision = s.items_revision;
            if (!s.loaded)
            {
                recent->clear();
                for (const auto& name : model.recent()) recent->addItem(string(name));
                recent->setVisible(recent->count() > 0);
                recentTitle->setVisible(recent->count() > 0);
            }
            emptyHint->setText(string(s.empty_hint));
            emptyHint->setVisible(!s.empty_hint.empty());
            items->setVisible(s.empty_hint.empty());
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
        font.setFamily(s.family.empty() ? QStringLiteral("Noto Sans CJK SC") : string(s.family));
        font.setPixelSize(qRound(s.font));
        font.setLetterSpacing(QFont::AbsoluteSpacing, s.letter_spacing);
        text->setFont(font);
        const bool changed = bodyRevision != s.body_revision;
        if (changed)
        {
            bodyRevision = s.body_revision;
            text->setPlainText(string(s.body));
            auto* root = text->document()->rootFrame();
            auto frame = root->frameFormat();
            frame.setTopMargin(!s.headings.empty() && s.headings[0] == 0 ? s.font : 4.);
            root->setFrameFormat(frame);
        }
        const int margin = qMax(qBound(16, text->viewport()->width() / 14, 44), (text->viewport()->width() - qRound(s.width)) / 2);
        const qreal lineHeight = s.line_height;
        if (changed || lastMargin != margin || lastHeight != lineHeight)
        {
            lastMargin = margin;
            lastHeight = lineHeight;
            auto block = QTextCursor(text->document());
            QTextBlockFormat format;
            format.setLineHeight(lineHeight, QTextBlockFormat::FixedHeight);
            format.setLeftMargin(margin);
            format.setRightMargin(margin);
            format.setBottomMargin(s.paragraph_gap);
            block.beginEditBlock();
            do
            {
                const int start = block.block().position();
                const bool heading = std::binary_search(s.headings.begin(), s.headings.end(), start);
                format.setTextIndent(
                    (start == 0 ? s.indent : !heading) ? qMin(2.0 * s.font, qMax(0.0, text->viewport()->width() - 2.0 * margin - 2.0 * s.font)) : 0.);
                format.setTopMargin(heading ? s.font : 0.);
                block.setBlockFormat(format);
            } while (block.movePosition(QTextCursor::NextBlock));
            block.endEditBlock();
        }
        text->verticalScrollBar()->setValue(qRound(s.scroll_y));
        reportVisible(s);
        const bool fast = s.scrolling || model.busy();
        timer.setInterval(fast ? 24 : 100);
        if (fast || s.dynamic)
            timer.start();
        else
            timer.stop();
        if (!changed && !colorsChanged)
            return;
        QList<QTextEdit::ExtraSelection> ranges;
        if (s.heading_ink != s.ink)
        {
            for (const int start : s.headings)
            {
                QTextEdit::ExtraSelection range;
                range.cursor = text->textCursor();
                range.cursor.setPosition(start);
                range.cursor.movePosition(QTextCursor::EndOfBlock, QTextCursor::KeepAnchor);
                range.format.setForeground(QColor::fromRgb(s.heading_ink));
                ranges << range;
            }
        }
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
        if (event->type() == QEvent::KeyPress && obj == windowHandle())
        {
            const auto* key = static_cast<QKeyEvent*>(event);
            if (key->matches(QKeySequence::Open))
            {
                choose();
                return true;
            }
            const bool ctrl = key->modifiers() & Qt::ControlModifier;
            const bool toggle = key->key() == Qt::Key_F5 || key->key() == Qt::Key_F11 || (ctrl && key->key() == Qt::Key_P);
            if (key->isAutoRepeat() && toggle)
                return true;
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
            if (key->key() == Qt::Key_Delete && focusWidget() == items && items->isVisible() && remove->isEnabled())
            {
                if (!key->isAutoRepeat() && items->currentRow() == model.snapshot(itemsRevision).selected)
                    send(Command::DeleteMark);
                return true;
            }
            if (focusWidget() == search && !toggle)
                return false;
            if (key->key() == Qt::Key_Slash && searchAction->isEnabled())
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
        auto* recents = menu("最近");
        connect(recents, &QMenu::aboutToShow, this, [this, recents] { populateRecent(recents); });
        toggleSidebar = action(toolbar, "目录", Command::ToggleSidebar);
        toolbar->addSeparator();
        chapters[0] = action(toolbar, "上章", Command::Chapter, -1);
        chapters[1] = action(toolbar, "下章", Command::Chapter, 1);
        mark = action(toolbar, "书签", Command::Mark);
        toolbar->addSeparator();
        auto* spacer = new QWidget;
        spacer->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Preferred);
        toolbar->addWidget(spacer);
        searchAction = toolbar->addAction("搜索", this, &Window::showFind);
        searchAction->setToolTip("搜索全文（/）");
        auto* style = menu("排版");
        automatic = action(toolbar, "滚动", Command::Auto);
        slower = action(toolbar, "减速", Command::Speed, -1);
        faster = action(toolbar, "加速", Command::Speed, 1);
        auto* more = menu("更多");
        more->addAction("章节规则", [this] { rule(); });
        action(more, "全屏", Command::Fullscreen);
        addToolBarBreak();
        findBar = addToolBar("全文搜索");
        findBar->setMovable(false);
        findBar->hide();
        search->setAccessibleName("全文搜索");
        search->setPlaceholderText("搜索全文    /");
        findBar->addWidget(search);
        const auto find = [this]
        {
            if (isFullScreen() || search->text().isEmpty())
                findBar->hide();
            text->setFocus();
            send(Command::Search, 0, search->text());
        };
        connect(search, &QLineEdit::returnPressed, this, find);
        findBar->addAction("查找", find);
        matches[0] = action(findBar, "上一个", Command::Find, -1);
        matches[1] = action(findBar, "下一个", Command::Find, 1);
        clearSearch = search->addAction(QIcon(), QLineEdit::TrailingPosition);
        clearSearch->setToolTip("清除");
        clearSearch->setVisible(false);
        connect(clearSearch, &QAction::triggered, this, [this]
        {
            search->clear();
            send(Command::Search);
            search->setFocus();
        });
        connect(search, &QLineEdit::textEdited, this, [this](const QString& value)
        {
            if (value.isEmpty())
                send(Command::Search);
        });
        connect(search, &QLineEdit::textChanged, this, [this](const QString& value) { clearSearch->setVisible(!value.isEmpty()); });
        findBar->addAction("关闭查找", this, &Window::closeFind);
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

        split->setObjectName("readingSplitter");
        sidebar->setObjectName("readingSidebar");
        search->setObjectName("searchInput");
        toolbar->setMovable(false);
        setCentralWidget(pages);
        setupWelcome();
        pages->addWidget(split);
        setAcceptDrops(true);
        text->setAcceptDrops(false);
        split->setHandleWidth(1);
        split->setChildrenCollapsible(false);
        split->addWidget(sidebar);
        split->addWidget(text);
        split->setStretchFactor(0, 0);
        split->setStretchFactor(1, 1);
        sidebar->setMinimumWidth(212);
        auto* layout = new QVBoxLayout(sidebar);
        layout->setContentsMargins(0, 0, 0, 0);
        layout->setSpacing(0);
        sidebar->setAttribute(Qt::WA_StyledBackground);
        tabs->setObjectName("sidebarTabs");
        tabs->setDrawBase(false);
        tabs->setExpanding(true);
        tabs->addTab("目录");
        tabs->addTab("书签");
        tabs->addTab("搜索");
        connect(
            tabs, &QTabBar::currentChanged, this, [this](int i) { send(i == 0   ? Command::Chapters
                                                                       : i == 1 ? Command::Marks
                                                                                : Command::Matches); });
        layout->addWidget(tabs);
        emptyHint->setWordWrap(true);
        emptyHint->setAlignment(Qt::AlignHCenter | Qt::AlignTop);
        emptyHint->setMargin(12);
        layout->addWidget(emptyHint, 1);
        layout->addWidget(items);
        footer = new QToolBar;
        layout->addWidget(footer);
        previous = action(footer, "上组", Command::ListPage, -1);
        next = action(footer, "下组", Command::ListPage, 1);
        remove = action(footer, "删除书签", Command::DeleteMark);
        items->setTextElideMode(Qt::ElideRight);
        items->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        connect(items, &QListWidget::itemClicked, this, [this](QListWidgetItem* item) { send(Command::Item, items->row(item)); });
        auto* activate = new QShortcut(QKeySequence(Qt::Key_Return), items);
        activate->setContext(Qt::WidgetShortcut);
        connect(activate, &QShortcut::activated, this, [this] { send(Command::Item, items->currentRow()); });
        text->setReadOnly(true);
        text->setVerticalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        text->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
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
        auto* pageActions = new QToolBar;
        action(pageActions, "上页", Command::Page, -1);
        action(pageActions, "下页", Command::Page, 1);
        statusBar()->addWidget(pageActions);
        statusBar()->addWidget(progress, 1);
        statusBar()->addPermanentWidget(searchStatus);
        statusBar()->addPermanentWidget(progressStatus);
        progress->setRange(0, 10000);
        connect(progress, &QSlider::sliderMoved, this, [this](int value) { send(Command::Jump, value); });
        connect(&timer, &QTimer::timeout, this, [this] { send(Command::Tick); });
        resize.setSingleShot(true);
        connect(&resize,
                &QTimer::timeout,
                this,
                [this]
                {
                    this->model.resize(text->viewport()->width() - 2 * qBound(16, text->viewport()->width() / 14, 44),
                                       text->viewport()->height() - 16);
                    refresh();
                });
        QMainWindow::setMinimumSize(720, 430);
        QMainWindow::resize(1100, 768);
        const int sidebarWidth = qRound(model.snapshot(itemsRevision).sidebar_width);
        split->setSizes({sidebarWidth, width() - sidebarWidth});
        connect(split, &QSplitter::splitterMoved, this, [this] { this->model.send(Command::SidebarWidth, sidebar->width(), {}); });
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
