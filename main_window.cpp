#include <QApplication>
#include <QDragEnterEvent>
#include <QDropEvent>
#include <QElapsedTimer>
#include <QFileInfo>
#include <QFontDialog>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QMenu>
#include <QMessageBox>
#include <QMimeData>
#include <QPainter>
#include <QScrollBar>
#include <QSplitter>
#include <QStackedWidget>
#include <QStatusBar>
#include <QTimer>
#include <QToolBar>
#include <QToolButton>

#include "log.h"
#include "main_window.h"
#include "novel_view.h"
#include "src/ui/reading_settings_panel.h"
#include "src/ui/welcome_page.h"

static constexpr int kMinimumSidebarWidth = 160;

static QColor interpolate_color(const QColor& c1, const QColor& c2, qreal progress)
{
    qreal r = c1.redF() + ((c2.redF() - c1.redF()) * progress);
    qreal g = c1.greenF() + ((c2.greenF() - c1.greenF()) * progress);
    qreal b = c1.blueF() + ((c2.blueF() - c1.blueF()) * progress);
    return QColor::fromRgbF(static_cast<float>(r), static_cast<float>(g), static_cast<float>(b));
}

static QString translucent(const QColor& color, qreal opacity)
{
    return QString("rgba(%1, %2, %3, %4)").arg(color.red()).arg(color.green()).arg(color.blue()).arg(qRound(opacity * 255));
}

static QString build_style_sheet(const reading_theme& theme)
{
    QString sheet = R"(
        QStatusBar { background: transparent; border: none; }
        QToolBar { background: transparent; border: none; border-bottom: 1px solid @line; spacing: 4px; padding: 5px; }
        QStatusBar::item { border: none; }
        QToolBar > QToolButton { color: @text; background: transparent; border: 1px solid transparent; border-radius: 4px; padding: 4px 10px; min-height: 20px; }
        QToolBar > QToolButton:hover { background: @hover; }
        QToolBar > QToolButton:checked { color: @accent; }
        QToolBar > QToolButton:focus { border-color: @accent; }
        QToolBar > QToolButton:disabled { color: @muted; }
        QToolBar > QToolButton::menu-indicator { image: none; }
        #searchInput { color: @text; background: @hover; border: 1px solid transparent; border-radius: 4px; padding: 0 8px; }
        #searchInput:focus { border-color: @accent; }
        #searchCount { color: @muted; padding: 0 4px; }
        #novelView, #chapterList, #welcomeRecentList { background: transparent; border: none; }
        #chapterList::item, #welcomeRecentList::item { color: @text; padding: 6px 10px; border-left: 3px solid transparent; }
        #chapterList::item:hover, #welcomeRecentList::item:hover { background: @hover; }
        #chapterList::item:selected, #welcomeRecentList::item:selected { background: @selected; border-left-color: @accent; }
        #chapterList QScrollBar:vertical, #welcomeRecentList QScrollBar:vertical { background: transparent; width: 10px; margin: 0; }
        #chapterList QScrollBar::handle:vertical, #welcomeRecentList QScrollBar::handle:vertical { background: @line; border-radius: 5px; min-height: 60px; }
        #chapterList QScrollBar::add-line, #chapterList QScrollBar::sub-line { height: 0; }
        #welcomeRecentList QScrollBar::add-line, #welcomeRecentList QScrollBar::sub-line { height: 0; }
        #chapterList QScrollBar::add-page, #chapterList QScrollBar::sub-page { background: transparent; }
        #welcomeRecentList QScrollBar::add-page, #welcomeRecentList QScrollBar::sub-page { background: transparent; }
        #readingSplitter::handle { background: @line; }
        #welcomeTitle { font-size: 24pt; font-weight: bold; }
        #welcomeRecentTitle { font-weight: bold; }
        #welcomeOpenButton { color: @on_accent; background: @accent; border: 2px solid transparent; border-radius: 4px; padding: 8px 20px; }
        #welcomeOpenButton:hover, #welcomeOpenButton:focus { border-color: @text; }
    )";
    sheet.replace("@text", theme.text.name());
    sheet.replace("@muted", theme.muted_text.name());
    sheet.replace("@accent", theme.accent.name());
    sheet.replace("@on_accent", theme.accent_text.name());
    sheet.replace("@hover", translucent(theme.text, 0.07));
    sheet.replace("@selected", translucent(theme.accent, 0.20));
    sheet.replace("@line", translucent(theme.text, 0.22));
    return sheet;
}

main_window::main_window(app_state* app_state, settings_manager* settings_manager, QWidget* parent)
    : QMainWindow(parent), app_state_(app_state), settings_manager_(settings_manager)
{
    setAcceptDrops(true);
    setup_ui();
    setup_timers();
    setup_color_schemes();
    setup_connections();
    apply_reading_style();
    apply_theme();
    setWindowTitle("TXT 小说阅读器");
    setMinimumSize(720, 480);
    resize(1024, 768);
    show_welcome_page();
}

main_window::~main_window() { delete transition_start_time_; }

void main_window::setup_ui()
{
    tray_icon_ = new tray_icon(this);
    connect(tray_icon_, &tray_icon::show_hide_triggered, this, [this]() { isVisible() ? hide() : show(); });
    connect(tray_icon_, &tray_icon::quit_triggered, this, [this]() { emit application_quit_triggered(); });
    tray_icon_->show();

    chapter_list_ = new QListWidget();
    chapter_list_->setObjectName("chapterList");
    chapter_list_->setMinimumWidth(kMinimumSidebarWidth);
    chapter_list_->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    chapter_list_->setUniformItemSizes(true);

    novel_view_ = new novel_view();
    novel_view_->setObjectName("novelView");
    novel_view_->setFrameShape(QFrame::NoFrame);
    novel_view_->setMinimumWidth(kMinimumSidebarWidth);

    splitter_ = new QSplitter(Qt::Horizontal);
    splitter_->setObjectName("readingSplitter");
    splitter_->setHandleWidth(1);
    splitter_->setChildrenCollapsible(false);
    splitter_->addWidget(chapter_list_);
    splitter_->addWidget(novel_view_);
    splitter_->setStretchFactor(1, 1);
    const int sidebar_width = settings_manager_->get_sidebar_width();
    splitter_->setSizes({sidebar_width, 1024 - sidebar_width});

    welcome_page_ = new welcome_page();
    welcome_page_->set_recent_files(settings_manager_->get_recent_files());

    pages_ = new QStackedWidget(this);
    pages_->addWidget(welcome_page_);
    pages_->addWidget(splitter_);
    setCentralWidget(pages_);

    settings_panel_ = new reading_settings_panel(settings_manager_, this);

    setup_more_menu();
    setup_tool_bar();
    setup_status_bar();
}

QAction* main_window::add_window_action(const QString& text, const QKeySequence& shortcut)
{
    auto* action = new QAction(text, this);
    action->setShortcut(shortcut);
    action->setToolTip(QString("%1（%2）").arg(text, shortcut.toString(QKeySequence::NativeText)));
    addAction(action);    // 工具栏隐藏或菜单收起时快捷键仍然有效
    return action;
}

void main_window::setup_more_menu()
{
    more_menu_ = new QMenu(this);

    scroll_action_ = add_window_action("自动滚动", Qt::Key_F5);
    scroll_action_->setCheckable(true);
    full_screen_action_ = add_window_action("全屏", Qt::Key_F11);
    full_screen_action_->setCheckable(true);
    auto* next_chapter = add_window_action("下一章", Qt::Key_N);
    auto* previous_chapter = add_window_action("上一章", Qt::Key_P);
    auto* chapter_regex = add_window_action("章节规则...", QKeySequence("Ctrl+R"));

    more_menu_->addActions({previous_chapter, next_chapter});
    more_menu_->addSeparator();
    more_menu_->addActions({scroll_action_, full_screen_action_});
    more_menu_->addSeparator();
    more_menu_->addAction(chapter_regex);

    leave_full_screen_action_ = add_window_action("退出全屏", Qt::Key_Escape);
    leave_full_screen_action_->setEnabled(false);

    connect(scroll_action_, &QAction::toggled, this, &main_window::on_auto_scroll_toggled);
    connect(full_screen_action_, &QAction::triggered, this, &main_window::toggle_full_screen);
    connect(leave_full_screen_action_, &QAction::triggered, this, &main_window::toggle_full_screen);
    connect(next_chapter, &QAction::triggered, this, &main_window::on_load_next_chapter_action);
    connect(previous_chapter, &QAction::triggered, this, &main_window::on_load_previous_chapter_action);
    connect(chapter_regex, &QAction::triggered, this, [this]() { emit regex_dialog_triggered(); });
}

void main_window::setup_tool_bar()
{
    main_tool_bar_ = addToolBar("Main");
    main_tool_bar_->setMovable(false);

    const auto add_menu_button = [this](const QString& text, QMenu* menu)
    {
        QAction* action = main_tool_bar_->addAction(text);
        action->setMenu(menu);
        qobject_cast<QToolButton*>(main_tool_bar_->widgetForAction(action))->setPopupMode(QToolButton::InstantPopup);
        return action;
    };

    toggle_list_action_ = main_tool_bar_->addAction("目录");
    toggle_list_action_->setCheckable(true);
    toggle_list_action_->setChecked(true);
    open_file_action_ = add_window_action("打开", QKeySequence::Open);
    main_tool_bar_->addAction(open_file_action_);
    recent_files_menu_ = new QMenu(this);
    recent_files_menu_->setToolTipsVisible(true);
    recent_files_action_ = add_menu_button("最近", recent_files_menu_);

    auto* spacer = new QWidget();
    spacer->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Preferred);
    main_tool_bar_->addWidget(spacer);

    search_input_ = new QLineEdit();
    search_input_->setObjectName("searchInput");
    search_input_->setPlaceholderText("搜索全文");
    search_input_->setAccessibleName("搜索全文");
    search_input_->setToolTip("搜索全文（Ctrl+F）");
    search_input_->setClearButtonEnabled(true);
    search_input_->setFixedWidth(160);
    search_input_->setSizePolicy(QSizePolicy::Fixed, QSizePolicy::Expanding);    // 与按钮等高，按钮高度随字体变化
    main_tool_bar_->addWidget(search_input_);
    search_count_label_ = new QLabel();
    search_count_label_->setObjectName("searchCount");
    search_count_action_ = main_tool_bar_->addWidget(search_count_label_);
    find_prev_action_ = main_tool_bar_->addAction("上一个");
    find_next_action_ = main_tool_bar_->addAction("下一个");
    find_prev_action_->setIconText("↑");
    find_next_action_->setIconText("↓");
    for (QAction* action : {find_prev_action_, find_next_action_})
    {
        main_tool_bar_->widgetForAction(action)->setAccessibleName(action->text());
    }

    reading_settings_action_ = main_tool_bar_->addAction("阅读设置");
    add_menu_button("更多", more_menu_);

    connect(add_window_action("搜索", QKeySequence::Find), &QAction::triggered, this, &main_window::focus_search);
    on_app_state_search_results_changed();
}

void main_window::setup_status_bar()
{
    status_chapter_label_ = new QLabel();
    status_progress_label_ = new QLabel();
    statusBar()->addWidget(status_chapter_label_, 1);
    statusBar()->addPermanentWidget(status_progress_label_);
    statusBar()->setSizeGripEnabled(false);
}

void main_window::setup_timers()
{
    auto_scroll_timer_ = new QTimer(this);
    auto_scroll_timer_->setInterval(settings_manager_->get_auto_scroll_speed());
    auto_save_timer_ = new QTimer(this);
    auto_save_timer_->start(8000);
    sidebar_save_timer_ = new QTimer(this);
    sidebar_save_timer_->setSingleShot(true);
    sidebar_save_timer_->setInterval(500);
    background_animation_timer_ = new QTimer(this);
    color_change_timer_ = new QTimer(this);
    transition_start_time_ = new QElapsedTimer();
}

void main_window::setup_connections()
{
    connect(open_file_action_, &QAction::triggered, this, [this]() { emit open_file_triggered(); });
    connect(welcome_page_, &welcome_page::open_requested, this, [this]() { emit open_file_triggered(); });
    // 打开文件会重建最近列表，等列表自己的点击处理结束后再执行
    connect(welcome_page_, &welcome_page::recent_file_requested, this, &main_window::open_recent_file_triggered, Qt::QueuedConnection);
    connect(toggle_list_action_, &QAction::toggled, chapter_list_, &QWidget::setVisible);
    connect(chapter_list_, &QListWidget::itemClicked, this, &main_window::on_chapter_list_item_clicked);
    connect(splitter_, &QSplitter::splitterMoved, sidebar_save_timer_, qOverload<>(&QTimer::start));
    connect(sidebar_save_timer_, &QTimer::timeout, this, [this]() { settings_manager_->set_sidebar_width(chapter_list_->width()); });

    connect(search_input_, &QLineEdit::returnPressed, this, [this]() { emit search_triggered(search_input_->text()); });
    connect(search_input_,
            &QLineEdit::textChanged,
            this,
            [this](const QString& text)
            {
                if (text.isEmpty())
                {
                    emit search_triggered("");
                }
            });
    connect(find_prev_action_, &QAction::triggered, this, [this]() { emit find_previous_result_triggered(); });
    connect(find_next_action_, &QAction::triggered, this, [this]() { emit find_next_result_triggered(); });

    connect(novel_view_, &novel_view::need_previous_chapter, this, [this]() { emit request_load_previous_chapter(); });
    connect(novel_view_, &novel_view::need_next_chapter, this, [this]() { emit request_load_next_chapter(); });
    connect(novel_view_->verticalScrollBar(), &QScrollBar::valueChanged, this, &main_window::update_progress_status);

    connect(auto_scroll_timer_, &QTimer::timeout, this, &main_window::perform_auto_scroll);
    connect(auto_save_timer_, &QTimer::timeout, this, [this]() { emit save_progress_requested(); });
    connect(background_animation_timer_, &QTimer::timeout, this, [this]() { update(); });
    connect(color_change_timer_, &QTimer::timeout, this, &main_window::change_to_next_color_scheme);

    connect(recent_files_menu_, &QMenu::aboutToShow, this, &main_window::populate_recent_files_menu);
    connect(reading_settings_action_,
            &QAction::triggered,
            this,
            [this]() { settings_panel_->popup_below(main_tool_bar_->widgetForAction(reading_settings_action_)); });
    connect(settings_panel_, &reading_settings_panel::font_dialog_requested, this, &main_window::on_select_font_dialog);
    connect(settings_panel_, &reading_settings_panel::theme_picked, this, &main_window::on_theme_picked);
    connect(settings_panel_, &reading_settings_panel::dynamic_background_toggled, this, &main_window::on_dynamic_background_toggled);

    connect(app_state_, &app_state::cleared, this, &main_window::on_app_state_cleared);
    connect(app_state_, &app_state::chapters_loaded, this, &main_window::on_app_state_chapters_loaded);
    connect(app_state_, &app_state::current_chapter_index_changed, this, &main_window::on_app_state_current_chapter_index_changed);
    connect(app_state_, &app_state::search_results_changed, this, &main_window::on_app_state_search_results_changed);

    connect(settings_manager_, &settings_manager::reading_style_changed, this, &main_window::apply_reading_style);
    connect(settings_manager_, &settings_manager::theme_changed, this, &main_window::apply_theme);
    connect(settings_manager_, &settings_manager::auto_scroll_speed_changed, auto_scroll_timer_, qOverload<int>(&QTimer::setInterval));
    connect(settings_manager_,
            &settings_manager::recent_files_changed,
            this,
            [this]() { welcome_page_->set_recent_files(settings_manager_->get_recent_files()); });
}

void main_window::closeEvent(QCloseEvent* event)
{
    emit save_progress_requested();
    if (tray_icon_->isVisible())
    {
        hide();
        event->ignore();
    }
    else
    {
        event->accept();
        emit application_quit_triggered();
    }
}

void main_window::changeEvent(QEvent* event)
{
    if (event->type() == QEvent::WindowStateChange)
    {
        const bool full_screen = isFullScreen();
        main_tool_bar_->setVisible(!full_screen);
        statusBar()->setVisible(!full_screen);
        full_screen_action_->setChecked(full_screen);
        leave_full_screen_action_->setEnabled(full_screen);
    }
    QMainWindow::changeEvent(event);
}

void main_window::toggle_full_screen() { setWindowState(windowState() ^ Qt::WindowFullScreen); }

void main_window::focus_search()
{
    main_tool_bar_->show();    // 全屏时工具栏是隐藏的
    search_input_->setFocus(Qt::ShortcutFocusReason);
    search_input_->selectAll();
}

void main_window::paintEvent(QPaintEvent* event)
{
    Q_UNUSED(event);
    QPainter painter(this);
    if (!is_dynamic_background_)
    {
        painter.fillRect(rect(), find_reading_theme(settings_manager_->get_theme_id()).background);
        return;
    }
    constexpr int transition_duration_ms = 5000;
    const qreal progress = qMin(static_cast<qreal>(transition_start_time_->elapsed()) / transition_duration_ms, 1.0);
    painter.fillRect(rect(), interpolate_color(current_color_, target_color_, progress));
}

void main_window::dragEnterEvent(QDragEnterEvent* event)
{
    if (event->mimeData()->hasUrls())
    {
        event->acceptProposedAction();
    }
}

void main_window::dropEvent(QDropEvent* event)
{
    const QMimeData* mimeData = event->mimeData();
    if (mimeData->hasUrls())
    {
        QList<QUrl> url_list = mimeData->urls();
        if (!url_list.isEmpty())
        {
            QString filePath = url_list.first().toLocalFile();
            if (!filePath.isEmpty())
            {
                if (QFileInfo(filePath).suffix().toLower() == "txt")
                {
                    QVariantMap file_info;
                    file_info["filePath"] = filePath;
                    file_info["regex"] = settings_manager_->get_chapter_regex();
                    emit open_recent_file_triggered(file_info);
                }
                else
                {
                    QMessageBox::warning(this, "文件类型不支持", "请拖拽 txt 格式的文本文件");
                }
            }
        }
    }
    event->acceptProposedAction();
}

void main_window::on_chapter_list_item_clicked(QListWidgetItem* item)
{
    int index = chapter_list_->row(item);
    emit chapter_selected(index);
}

void main_window::perform_auto_scroll()
{
    QScrollBar* scrollBar = novel_view_->verticalScrollBar();
    if (scrollBar->value() >= scrollBar->maximum())
    {
        scroll_action_->setChecked(false);
        return;
    }
    scrollBar->setValue(scrollBar->value() + 1);
}

void main_window::on_auto_scroll_toggled(bool enabled)
{
    if (enabled)
    {
        auto_scroll_timer_->start();
    }
    else
    {
        auto_scroll_timer_->stop();
    }
}

void main_window::setup_color_schemes()
{
    color_schemes_.append(QColor("#E0E6F8"));
    color_schemes_.append(QColor("#D7EEF9"));
    color_schemes_.append(QColor("#D7F9E9"));
    color_schemes_.append(QColor("#E3F8F1"));
    color_schemes_.append(QColor("#F8F0D5"));
    color_schemes_.append(QColor("#F7F3E9"));
    color_schemes_.append(QColor("#F9DED7"));
    color_schemes_.append(QColor("#F8E5E0"));
    color_schemes_.append(QColor("#E2E8F0"));
    color_schemes_.append(QColor("#EBE8F9"));
    color_schemes_.append(QColor("#F5F5DC"));
    if (!color_schemes_.isEmpty())
    {
        current_color_ = color_schemes_.first();
        target_color_ = color_schemes_.first();
    }
}

void main_window::change_to_next_color_scheme()
{
    if (color_schemes_.size() < 2)
    {
        return;
    }
    current_color_ = target_color_;
    scheme_index_ = (scheme_index_ + 1) % static_cast<int>(color_schemes_.size());
    target_color_ = color_schemes_[scheme_index_];
    transition_start_time_->restart();
}

void main_window::on_dynamic_background_toggled(bool enabled)
{
    is_dynamic_background_ = enabled;
    if (enabled)
    {
        change_to_next_color_scheme();
        background_animation_timer_->start(1200);
        color_change_timer_->start(5000);
    }
    else
    {
        background_animation_timer_->stop();
        color_change_timer_->stop();
    }
    apply_theme();
}

void main_window::on_theme_picked(const QString& theme_id)
{
    if (is_dynamic_background_)
    {
        settings_panel_->set_dynamic_background(false);
        on_dynamic_background_toggled(false);
    }
    settings_manager_->set_theme_id(theme_id);
}

void main_window::apply_theme()
{
    // 动态背景都是浅色，文字固定用浅色主题的配色
    const reading_theme theme = is_dynamic_background_ ? reading_themes().first() : find_reading_theme(settings_manager_->get_theme_id());
    // 有样式表的窗口不会把自己的调色板传给子控件，主题只能设在应用上
    QApplication::setPalette(theme.palette());
    setStyleSheet(build_style_sheet(theme));
    update();
}

void main_window::populate_recent_files_menu()
{
    recent_files_menu_->clear();
    const QVariantList recent_files = settings_manager_->get_recent_files();
    if (recent_files.isEmpty())
    {
        recent_files_menu_->addAction("（无最近文件）")->setEnabled(false);
    }
    for (const QVariant& file_variant : recent_files)
    {
        const QVariantMap file_info = file_variant.toMap();
        const QString file_path = file_info.value("filePath").toString();
        QAction* action = recent_files_menu_->addAction(QFileInfo(file_path).fileName());
        action->setToolTip(file_path);
        connect(action, &QAction::triggered, this, [this, file_info]() { emit open_recent_file_triggered(file_info); });
    }
    recent_files_menu_->addSeparator();
    QAction* clear_action = recent_files_menu_->addAction("清空列表");
    clear_action->setEnabled(!recent_files.isEmpty());
    connect(clear_action, &QAction::triggered, this, [this]() { emit clear_recent_files_triggered(); });
}

void main_window::on_select_font_dialog()
{
    bool ok;
    const QFont font = QFontDialog::getFont(&ok, settings_manager_->get_font(), this, "选择字体");
    if (ok)
    {
        settings_manager_->set_font(font);
    }
}

void main_window::apply_reading_style() { novel_view_->set_reading_style(settings_manager_->get_reading_style()); }

void main_window::show_welcome_page()
{
    pages_->setCurrentWidget(welcome_page_);
    toggle_list_action_->setEnabled(false);
    set_status_message("", "");
}

void main_window::show_reading_page()
{
    pages_->setCurrentWidget(splitter_);
    toggle_list_action_->setEnabled(true);
    novel_view_->setFocus();
}

void main_window::set_status_message(const QString& chapter_text, const QString& progress_text)
{
    status_chapter_label_->setText(chapter_text);
    status_progress_label_->setText(progress_text);
}

void main_window::show_transient_status_message(const QString& message, int timeout) { statusBar()->showMessage(message, timeout); }

void main_window::clear_novel_view() { novel_view_->clear_content(); }

void main_window::append_chapter_to_view(int chapter_index, const QString& content)
{
    novel_view_->append_chapter_content(chapter_index, content, app_state_->chapters()[chapter_index].has_heading);
    update_progress_status();
}

void main_window::prepend_chapter_to_view(int chapter_index, const QString& content)
{
    novel_view_->prepend_chapter_content(chapter_index, content, app_state_->chapters()[chapter_index].has_heading);
}

bool main_window::scroll_to_top(const txtreader::parser::ChapterPosition& position) { return novel_view_->scroll_to_top(position); }

bool main_window::scroll_to_center(const txtreader::parser::ChapterPosition& position) { return novel_view_->scroll_to_center(position); }

void main_window::set_search_highlight(const QString& keyword, const txtreader::parser::ChapterPosition& current_match)
{
    novel_view_->set_search_highlight(keyword, current_match);
}

int main_window::first_displayed_chapter_index() const { return novel_view_->first_displayed_chapter_index(); }

int main_window::last_displayed_chapter_index() const { return novel_view_->last_displayed_chapter_index(); }

bool main_window::is_chapter_displayed(int chapter_index) const { return novel_view_->is_chapter_displayed(chapter_index); }

bool main_window::needs_next_chapter() const { return novel_view_->needs_next_chapter(); }

txtreader::parser::ChapterPosition main_window::reading_position() const { return novel_view_->reading_position(); }

void main_window::on_app_state_cleared()
{
    chapter_list_->clear();
    novel_view_->clear_content();
    search_input_->clear();
    scroll_action_->setChecked(false);
    show_reading_page();
}

void main_window::on_app_state_chapters_loaded()
{
    for (const auto& chapter : app_state_->chapters())
    {
        auto* item = new QListWidgetItem(chapter.title, chapter_list_);
        item->setToolTip(chapter.title);
    }
}

void main_window::on_app_state_current_chapter_index_changed(int index)
{
    chapter_list_->blockSignals(true);
    chapter_list_->setCurrentRow(index);
    chapter_list_->blockSignals(false);
    ensure_chapter_is_visible(index);
}

void main_window::update_progress_status()
{
    const auto position = novel_view_->reading_position();
    if (!position.is_valid() || position.chapter_index >= app_state_->total_chapters())
    {
        return;
    }

    status_chapter_label_->setText(" " + app_state_->chapters()[position.chapter_index].title);
    const double progress = static_cast<double>(app_state_->to_text_offset(position)) * 100.0 / static_cast<double>(app_state_->text_length());
    status_progress_label_->setText(QString("进度: %1% ").arg(progress, 0, 'f', 2));
    app_state_->set_current_chapter_index(position.chapter_index);
}

void main_window::on_app_state_search_results_changed()
{
    const int total = app_state_->total_search_results();
    const bool has_results = total > 0;
    search_count_label_->setText(QString("%1 / %2").arg(app_state_->current_search_result_index() + 1).arg(total));
    for (QAction* action : {search_count_action_, find_prev_action_, find_next_action_})
    {
        action->setVisible(has_results);
    }
    if (!has_results)
    {
        novel_view_->clear_search();
    }
}

void main_window::ensure_chapter_is_visible(int chapter_index)
{
    if (chapter_index < 0 || chapter_index >= chapter_list_->count())
    {
        return;
    }
    QListWidgetItem* item = chapter_list_->item(chapter_index);
    if (item != nullptr)
    {
        chapter_list_->scrollToItem(item, QAbstractItemView::PositionAtCenter);
    }
}

void main_window::on_load_next_chapter_action()
{
    int current_index = app_state_->current_chapter_index();
    if (current_index + 1 < app_state_->total_chapters())
    {
        emit chapter_selected(current_index + 1);
    }
}

void main_window::on_load_previous_chapter_action()
{
    int current_index = app_state_->current_chapter_index();
    if (current_index - 1 >= 0)
    {
        emit chapter_selected(current_index - 1);
    }
}
