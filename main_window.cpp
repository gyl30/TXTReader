#include <algorithm>
#include <iterator>
#include <utility>

#include <QApplication>
#include <QDragEnterEvent>
#include <QDropEvent>
#include <QFileInfo>
#include <QGridLayout>
#include <QLabel>
#include <QLineEdit>
#include <QMenu>
#include <QMimeData>
#include <QScreen>
#include <QScrollBar>
#include <QSplitter>
#include <QTimer>
#include <QToolButton>
#include <QWindow>

#include "log.h"
#include "main_window.h"
#include "novel_view.h"
#include "src/encoding/file_name_repair.h"
#include "src/parser/excerpt.h"
#include "src/ui/app_theme.h"
#include "src/ui/dialogs.h"
#include "src/ui/plain_text.h"
#include "src/ui/reader_appearance.h"
#include "src/ui/reader_toolbar.h"
#include "src/ui/reading_sidebar.h"
#include "src/ui/reading_splitter.h"
#include "src/ui/reading_status_bar.h"
#include "src/ui/theme_icons.h"
#include "src/ui/window_chrome.h"

static constexpr int kMinimumReadingWidth = 160;
static constexpr int kSwitchNoticeDuration = 1500;
static constexpr qsizetype kSearchExcerptLeading = 6;    // 侧栏较窄，关键字要靠前才看得见
static const QString kApplicationTitle = QStringLiteral("TXT 小说阅读器");

static QColor interpolate_color(const QColor& c1, const QColor& c2, qreal progress)
{
    qreal r = c1.redF() + ((c2.redF() - c1.redF()) * progress);
    qreal g = c1.greenF() + ((c2.greenF() - c1.greenF()) * progress);
    qreal b = c1.blueF() + ((c2.blueF() - c1.blueF()) * progress);
    return QColor::fromRgbF(static_cast<float>(r), static_cast<float>(g), static_cast<float>(b));
}

main_window::main_window(app_state* app_state, settings_manager* settings_manager, QWidget* parent)
    : QMainWindow(parent), app_state_(app_state), settings_manager_(settings_manager)
{
    setAcceptDrops(true);
    setup_ui();
    setup_timers();
    setup_connections();
    apply_reading_style();
    window_chrome::install(this);
    apply_theme();
    tray_icon_->show();
    setMinimumHeight(430);
    resize(1024, 768);
    setWindowTitle(kApplicationTitle);
    set_reading_actions_enabled(false);
    set_status_message("就绪", "进度: --%");
}

void main_window::setup_ui()
{
    tray_icon_ = new tray_icon(this);
    connect(tray_icon_, &tray_icon::show_hide_triggered, this, [this]() { isVisible() ? hide() : show(); });
    connect(tray_icon_, &tray_icon::quit_triggered, this, [this]() { emit application_quit_triggered(); });

    sidebar_ = new reading_sidebar();

    novel_view_ = new novel_view();
    novel_view_->setObjectName("novelView");
    novel_view_->setMinimumWidth(kMinimumReadingWidth);

    splitter_ = new reading_splitter();
    splitter_->addWidget(sidebar_);
    splitter_->addWidget(novel_view_);
    splitter_->setStretchFactor(1, 1);
    const int sidebar_width = settings_manager_->get_sidebar_width();
    splitter_->setSizes({sidebar_width, 1024 - sidebar_width});

    setup_shortcuts();
    setup_tool_bar();
    auto* content = new QWidget();
    search_feedback_ = new QLabel(content);
    search_feedback_->setObjectName("searchFeedback");
    search_feedback_->setTextFormat(Qt::PlainText);
    search_feedback_->setAttribute(Qt::WA_TransparentForMouseEvents);
    search_feedback_->hide();
    auto* layout = new QGridLayout(content);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(0);
    layout->addWidget(tools_, 0, 0);
    layout->addWidget(splitter_, 1, 0);
    layout->addWidget(search_feedback_, 1, 0, Qt::AlignRight | Qt::AlignBottom);
    search_feedback_->raise();
    layout->setRowStretch(1, 1);
    setCentralWidget(content);
    setup_status_bar();
    on_app_state_search_results_changed();
}

QAction* main_window::add_window_action(const QString& text, const QKeySequence& shortcut)
{
    auto* action = new QAction(text, this);
    action->setShortcut(shortcut);
    action->setToolTip(QString("%1（%2）").arg(text, shortcut.toString(QKeySequence::NativeText)));
    addAction(action);    // 工具栏隐藏或菜单收起时快捷键仍然有效
    return action;
}

void main_window::setup_shortcuts()
{
    auto* full_screen = add_window_action("全屏", QKeySequence("Ctrl+P"));
    full_screen->setAutoRepeat(false);
    connect(full_screen, &QAction::triggered, this, &main_window::toggle_full_screen);
    auto* rule = add_window_action("章节规则", QKeySequence("Ctrl+R"));
    rule->setAutoRepeat(false);
    connect(rule, &QAction::triggered, this, &main_window::regex_dialog_triggered);
    search_action_ = add_window_action("搜索", QKeySequence("/"));
    connect(search_action_, &QAction::triggered, this, &main_window::focus_search);
    connect(add_window_action("退出", Qt::Key_Escape), &QAction::triggered, this, &main_window::on_escape);

    // 与 vim 的移动命令一致
    const auto add_motion = [this](const QString& text, const char* keys, const std::function<void()>& move)
    {
        QAction* action = add_window_action(text, QKeySequence(keys));
        connect(action, &QAction::triggered, this, move);
        motion_actions_.append(action);
    };
    add_motion("向下一行", "J", [this]() { novel_view_->scroll_by_lines(1); });
    add_motion("向上一行", "K", [this]() { novel_view_->scroll_by_lines(-1); });
    add_motion("向下半页", "Ctrl+D", [this]() { novel_view_->scroll_by_pages(0.5); });
    add_motion("向上半页", "Ctrl+U", [this]() { novel_view_->scroll_by_pages(-0.5); });
    add_motion("向下一页", "Ctrl+F", [this]() { novel_view_->scroll_by_pages(1); });
    add_motion("向上一页", "Ctrl+B", [this]() { novel_view_->scroll_by_pages(-1); });
    add_motion("全书开头", "G,G", [this]() { emit book_start_triggered(); });
    add_motion("全书末尾", "Shift+G", [this]() { emit book_end_triggered(); });
    add_motion("下一章", "],]", [this]() { on_load_next_chapter_action(); });
    add_motion("添加或删除书签", "M", [this]() { emit bookmark_toggled(novel_view_->top_line()); });
    add_motion("撤销删除书签", "Ctrl+Z",
               [this]()
               {
                   if (!search_input_->hasFocus())
                   {
                       emit bookmark_undo_requested();
                   }
               });
    add_motion("书签列表", "'", [this]() { show_bookmarks(); });
    add_motion("上一章", "[,[", [this]() { on_load_previous_chapter_action(); });
}

void main_window::setup_tool_bar()
{
    tools_ = new reader_toolbar();
    const auto add_command = [this](const QString& text, const QString& icon, auto callback)
    {
        connect(tools_->add_command(text, icon), &QAction::triggered, this, callback);
    };
    open_file_action_ = add_window_action("打开", QKeySequence::Open);
    tools_->add_command(open_file_action_, "open");
    recent_files_menu_ = new QMenu(this);
    recent_files_menu_->setToolTipsVisible(true);
    auto* recent = tools_->add_command("最近", "recent");
    recent->setMenu(recent_files_menu_);
    auto* recent_button = qobject_cast<QToolButton*>(tools_->widgetForAction(recent));
    recent_button->setPopupMode(QToolButton::InstantPopup);
    toggle_list_action_ = tools_->add_command("目录", "contents");
    tools_->addSeparator();

    add_command("设置字体", "font", &main_window::on_select_font_dialog);
    add_command("字体+", "font-larger", [this]() { change_font_size(2.0); });
    add_command("字体-", "font-smaller", [this]() { change_font_size(-2.0); });
    add_command("行距+", "line-taller", [this]() { change_line_spacing(0.1); });
    add_command("行距-", "line-shorter", [this]() { change_line_spacing(-0.1); });
    add_command("字距+", "spacing-wider", [this]() { change_letter_spacing(0.5); });
    add_command("字距-", "spacing-narrower", [this]() { change_letter_spacing(-0.5); });
    tools_->addSeparator();

    scroll_action_ = add_window_action("自动滚动", Qt::Key_F5);
    scroll_action_->setAutoRepeat(false);
    scroll_action_->setCheckable(true);
    tools_->add_command(scroll_action_, "scroll", "stop");
    // 设置保存的是滚动一像素的间隔，间隔越小速度越快。
    add_command("加速", "faster", [this]() { settings_manager_->set_auto_scroll_speed(settings_manager_->get_auto_scroll_speed() - 1); });
    add_command("减速", "slower", [this]() { settings_manager_->set_auto_scroll_speed(settings_manager_->get_auto_scroll_speed() + 1); });
    tools_->addSeparator();
    dynamic_background_action_ = tools_->add_command("动态背景", "animate");
    dynamic_background_action_->setCheckable(true);
    dynamic_background_action_->setToolTip("开启动态背景");
    tools_->widgetForAction(dynamic_background_action_)->setStyleSheet("QToolButton:checked { background: rgba(76, 145, 210, 0.16); }");
    switch_background_action_ = tools_->add_command("切换背景", "background");
    auto* theme = add_window_action("切换主题", QKeySequence("Ctrl+T"));
    tools_->add_command(theme, "theme");
    connect(theme, &QAction::triggered, this, &main_window::switch_to_next_theme);

    search_input_ = new QLineEdit();
    search_input_->setObjectName("searchInput");
    search_input_->setPlaceholderText("搜索...");
    search_input_->setAccessibleName("搜索全文");
    search_input_->setToolTip("搜索全文（/）");
    clear_search_action_ = search_input_->addAction(QIcon(), QLineEdit::TrailingPosition);
    clear_search_action_->setToolTip("清除");
    clear_search_action_->setVisible(false);
    connect(clear_search_action_, &QAction::triggered, search_input_, &QLineEdit::clear);
    tools_->add_search_field(search_input_);
    find_prev_action_ = add_window_action("上一个", QKeySequence("Shift+N"));
    find_next_action_ = add_window_action("下一个", QKeySequence("N"));
    tools_->add_command(find_prev_action_, "previous");
    tools_->add_command(find_next_action_, "next");
}

void main_window::change_font_size(qreal delta)
{
    QFont font = settings_manager_->get_font();
    font.setPointSizeF(qMax(8.0, font.pointSizeF() + delta));
    settings_manager_->set_font(font);
}

void main_window::change_line_spacing(qreal delta)
{
    settings_manager_->set_line_spacing(settings_manager_->get_reading_style().line_spacing + delta);
}

void main_window::change_letter_spacing(qreal delta)
{
    settings_manager_->set_letter_spacing(settings_manager_->get_reading_style().letter_spacing + delta);
}

void main_window::setup_status_bar()
{
    status_bar_ = new reading_status_bar(this);
    setStatusBar(status_bar_);
    connect(status_bar_, &reading_status_bar::search_feedback_changed, this, [this](const QString& text)
    {
        search_feedback_->setText(text);
        search_feedback_->setVisible(isFullScreen() && !text.isEmpty());
    });
}

void main_window::setup_timers()
{
    auto_scroll_timer_ = new QTimer(this);
    auto_scroll_timer_->setTimerType(Qt::PreciseTimer);
    auto_save_timer_ = new QTimer(this);
    auto_save_timer_->setSingleShot(true);
    auto_save_timer_->setInterval(8000);
    sidebar_save_timer_ = new QTimer(this);
    sidebar_save_timer_->setSingleShot(true);
    sidebar_save_timer_->setInterval(500);
    background_animation_timer_ = new QTimer(this);
    background_animation_timer_->setInterval(1200);
}

void main_window::setup_connections()
{
    connect(open_file_action_, &QAction::triggered, this, [this]() { emit open_file_triggered(); });
    connect(scroll_action_, &QAction::toggled, this, &main_window::on_auto_scroll_toggled);
    connect(toggle_list_action_, &QAction::triggered, this, [this]() { sidebar_->setVisible(sidebar_->isHidden()); });
    connect(sidebar_, &reading_sidebar::chapter_selected, this, &main_window::chapter_selected);
    connect(sidebar_, &reading_sidebar::bookmark_selected, this, &main_window::bookmark_selected);
    connect(sidebar_, &reading_sidebar::bookmark_removal_requested, this, &main_window::bookmark_removal_requested);
    connect(sidebar_, &reading_sidebar::search_result_selected, this, &main_window::search_result_selected);
    connect(splitter_, &QSplitter::splitterMoved, sidebar_save_timer_, qOverload<>(&QTimer::start));
    connect(sidebar_save_timer_, &QTimer::timeout, this, [this]() { settings_manager_->set_sidebar_width(sidebar_->width()); });

    connect(search_input_, &QLineEdit::returnPressed, this, &main_window::submit_search);
    connect(search_input_,
            &QLineEdit::textChanged,
            this,
            [this](const QString& text)
            {
                clear_search_action_->setVisible(!text.isEmpty());
                if (text.isEmpty())
                {
                    emit search_triggered("");
                }
            });
    connect(find_prev_action_, &QAction::triggered, this, [this]() { emit find_previous_result_triggered(); });
    connect(find_next_action_, &QAction::triggered, this, [this]() { emit find_next_result_triggered(); });

    connect(novel_view_, &novel_view::context_menu_requested, this, &main_window::show_reading_menu);
    connect(novel_view_, &novel_view::need_previous_chapter, this, [this]() { emit request_load_previous_chapter(); });
    connect(novel_view_, &novel_view::need_next_chapter, this, [this]() { emit request_load_next_chapter(); });
    connect(novel_view_->verticalScrollBar(), &QScrollBar::valueChanged, this, &main_window::update_progress_status);

    connect(auto_scroll_timer_, &QTimer::timeout, this, &main_window::perform_auto_scroll);
    connect(auto_save_timer_, &QTimer::timeout, this, [this]() { emit save_progress_requested(); });
    connect(background_animation_timer_, &QTimer::timeout, this, &main_window::apply_background);

    connect(recent_files_menu_, &QMenu::aboutToShow, this, &main_window::populate_recent_files_menu);
    connect(dynamic_background_action_, &QAction::toggled, this, &main_window::on_dynamic_background_toggled);
    connect(switch_background_action_, &QAction::triggered, this, &main_window::switch_to_next_background);

    connect(app_state_, &app_state::cleared, this, &main_window::on_app_state_cleared);
    connect(app_state_, &app_state::chapters_loaded, this, &main_window::on_app_state_chapters_loaded);
    connect(app_state_, &app_state::current_chapter_index_changed, this, &main_window::on_app_state_current_chapter_index_changed);
    connect(app_state_, &app_state::bookmarks_changed, this, &main_window::on_app_state_bookmarks_changed);
    connect(app_state_, &app_state::search_results_changed, this, &main_window::on_app_state_search_results_changed);
    connect(app_state_, &app_state::current_search_result_changed, this, &main_window::on_app_state_current_search_result_changed);

    connect(settings_manager_,
            &settings_manager::reading_style_changed,
            this,
            [this]()
            {
                apply_reading_style();
                if (isVisible())
                {
                    QCoreApplication::sendPostedEvents(this, QEvent::UpdateRequest);
                }
            });
    connect(settings_manager_, &settings_manager::theme_changed, this, &main_window::apply_theme);
    connect(settings_manager_, &settings_manager::background_changed, this, &main_window::apply_background);
    connect(settings_manager_, &settings_manager::auto_scroll_speed_changed, this, &main_window::update_scroll_interval);
}

void main_window::showEvent(QShowEvent* event)
{
    QMainWindow::showEvent(event);
    update_scroll_interval();
    if (QWindow* handle = windowHandle())
    {
        handle->installEventFilter(this);
        connect(handle, &QWindow::screenChanged, this, &main_window::update_scroll_interval, Qt::UniqueConnection);
    }
    update_reading_timers();
}

bool main_window::eventFilter(QObject* watched, QEvent* event)
{
    if (event->type() == QEvent::Expose && watched == windowHandle())
    {
        const bool animating = background_animation_timer_->isActive();
        update_reading_timers();
        if (!animating && background_animation_timer_->isActive())
        {
            apply_background();    // 重新露出的第一帧就用当前颜色，不等下一次定时
        }
    }
    return QMainWindow::eventFilter(watched, event);
}

void main_window::hideEvent(QHideEvent* event)
{
    auto_scroll_timer_->stop();
    background_animation_timer_->stop();
    auto_save_timer_->stop();
    emit save_progress_requested();
    QMainWindow::hideEvent(event);
}

void main_window::closeEvent(QCloseEvent* event)
{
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

bool main_window::event(QEvent* event)
{
    if (event->type() == QEvent::ApplicationFontChange)
    {
        // Qt 先通知顶层窗口，再更新继承的字体。等传播结束后刷新样式表中的字体和布局。
        QTimer::singleShot(0, this, &main_window::apply_theme);
    }
    return QMainWindow::event(event);
}

void main_window::changeEvent(QEvent* event)
{
    if (event->type() == QEvent::WindowStateChange)
    {
        update_reading_timers();
        const bool full_screen = isFullScreen();
        tools_->setVisible(!full_screen);
        status_bar_->setVisible(!full_screen);
        search_feedback_->setVisible(full_screen && !search_feedback_->text().isEmpty());
        if (search_input_->hasFocus())
        {
            novel_view_->setFocus();
        }
    }
    QMainWindow::changeEvent(event);
}

void main_window::toggle_full_screen() { setWindowState(windowState() ^ Qt::WindowFullScreen); }

void main_window::focus_search()
{
    tools_->show();
    search_input_->setFocus(Qt::ShortcutFocusReason);
    search_input_->selectAll();
}

void main_window::submit_search()
{
    emit search_triggered(search_input_->text());
    leave_search();
}

void main_window::leave_search()
{
    tools_->setVisible(!isFullScreen());
    // 焦点离开输入框，单键快捷键才能生效
    search_input_->clearFocus();
    novel_view_->setFocus();
}

void main_window::on_escape()
{
    if (search_input_->hasFocus() || (isFullScreen() && tools_->isVisible()))
    {
        search_input_->setText(app_state_->search_keyword());
        leave_search();
    }
    else if (isFullScreen())
    {
        toggle_full_screen();
    }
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
                    show_warning(this, "文件类型不支持", "请拖拽 txt 格式的文本文件");
                }
            }
        }
    }
    event->acceptProposedAction();
}

void main_window::update_scroll_interval()
{
    const int ms_per_pixel = settings_manager_->get_auto_scroll_speed();
    const qreal refresh = screen() ? screen()->refreshRate() : 60;
    const qreal frame_ms = 1000.0 / (refresh > 0 ? refresh : 60);
    scroll_step_ = std::max(1, qRound(frame_ms / ms_per_pixel));
    // 分数缩放时，Qt 只有移动整数个物理像素才能复用已绘制的正文。
    const qreal scale = devicePixelRatioF();
    const auto aligned = [scale](int step) { return qFuzzyCompare(step * scale, qreal(qRound(step * scale))); };
    if (scroll_step_ >= 3 && !aligned(scroll_step_))
    {
        const int adjacent = scroll_step_ + (scroll_step_ * ms_per_pixel < frame_ms ? 1 : -1);
        if (aligned(adjacent))
        {
            scroll_step_ = adjacent;
        }
    }
    auto_scroll_timer_->setInterval(scroll_step_ * ms_per_pixel);
}

void main_window::perform_auto_scroll()
{
    QScrollBar* scrollBar = novel_view_->verticalScrollBar();
    if (scrollBar->value() >= scrollBar->maximum())
    {
        scroll_action_->setChecked(false);
        return;
    }
    scrollBar->setValue(scrollBar->value() + scroll_step_);
}

void main_window::on_auto_scroll_toggled(bool enabled)
{
    scroll_action_->setText(enabled ? "停止滚动" : "自动滚动");
    scroll_action_->setToolTip(enabled ? "停止滚动（F5）" : "自动滚动（F5）");
    update_reading_timers();
}

void main_window::update_reading_timers()
{
    const bool reading = isVisible() && !isMinimized() && scroll_action_->isEnabled();
    const auto run = [](QTimer* timer, bool enabled)
    {
        if (!enabled)
        {
            timer->stop();
        }
        else if (!timer->isActive())
        {
            timer->start();
        }
    };
    run(auto_scroll_timer_, reading && scroll_action_->isChecked());
    // 切到其他工作区时窗口仍算可见，画面却无人看到；滚动会改变阅读位置，不随之停止
    const bool exposed = windowHandle() != nullptr && windowHandle()->isExposed();
    run(background_animation_timer_, reading && exposed && dynamic_background_action_->isChecked());
}

void main_window::on_dynamic_background_toggled(bool enabled)
{
    dynamic_background_action_->setToolTip(enabled ? "关闭动态背景" : "开启动态背景");
    switch_background_action_->setEnabled(!enabled);
    if (enabled)
    {
        background_clock_.start();
    }
    update_reading_timers();
    apply_background();
}

// 当前项不在列表里时从第一项开始
template <typename item>
static item next_in_cycle(const QList<item>& items, const QString& current_id)
{
    const auto current = std::find_if(items.begin(), items.end(), [&current_id](const item& candidate) { return candidate.id == current_id; });
    return current == items.end() || std::next(current) == items.end() ? items.first() : *std::next(current);
}

void main_window::switch_to_next_theme()
{
    const app_theme theme = next_in_cycle(app_themes(), settings_manager_->get_theme_id());
    settings_manager_->set_theme_id(theme.id);
    show_transient_status_message("主题：" + theme.name, kSwitchNoticeDuration);
    present_appearance();
}

void main_window::switch_to_next_background()
{
    const reading_background background = next_in_cycle(reading_backgrounds(), settings_manager_->get_background_id());
    settings_manager_->set_background_id(background.id);
    show_transient_status_message("背景：" + background.name, kSwitchNoticeDuration);
    present_appearance();
}

void main_window::present_appearance()
{
    if (!isVisible())
    {
        return;
    }
    // 只结算主窗口的布局。状态栏先按新样式确定高度，再由窗口分配剩余空间。
    const auto finish_layout = [this]
    {
        if (auto* title = menuWidget())
        {
            QCoreApplication::sendPostedEvents(title, QEvent::LayoutRequest);
        }
        QCoreApplication::sendPostedEvents(sidebar_, QEvent::LayoutRequest);
        QCoreApplication::sendPostedEvents(novel_view_, QEvent::LayoutRequest);
        QCoreApplication::sendPostedEvents(splitter_, QEvent::LayoutRequest);
        QCoreApplication::sendPostedEvents(tools_, QEvent::LayoutRequest);
        QCoreApplication::sendPostedEvents(status_bar_, QEvent::LayoutRequest);
        QCoreApplication::sendPostedEvents(centralWidget(), QEvent::LayoutRequest);
        QCoreApplication::sendPostedEvents(this, QEvent::LayoutRequest);
    };
    finish_layout();
    status_bar_->updateGeometry();
    finish_layout();
    QCoreApplication::sendPostedEvents(this, QEvent::UpdateRequest);
}

void main_window::apply_theme()
{
    apply_reader_theme(this, find_app_theme(settings_manager_->get_theme_id()));
    const QIcon icon = load_theme_icon(theme_icon::app);
    QApplication::setWindowIcon(icon);
    tray_icon_->set_icon(icon);
    clear_search_action_->setIcon(load_theme_icon(theme_icon::clear));
    apply_background();
    tools_->update_metrics();
    setMinimumWidth(qMax(720, tools_->minimumSizeHint().width() + contentsMargins().left() + contentsMargins().right()));
}

void main_window::apply_background()
{
    reading_background paper = find_reading_background(settings_manager_->get_background_id());
    if (dynamic_background_action_->isChecked())
    {
        constexpr int transition_duration_ms = 5000;
        const qint64 elapsed = background_clock_.elapsed();
        const auto scheme = elapsed / transition_duration_ms;
        const qreal progress = qreal(elapsed % transition_duration_ms) / transition_duration_ms;
        const bool dark = paper.is_dark();
        const QList<QColor>& colors = dynamic_background_colors(dark);
        paper = find_reading_background(dark ? "charcoal" : "cream");
        paper.color = interpolate_color(colors[scheme % colors.size()], colors[(scheme + 1) % colors.size()], progress);
    }
    apply_reader_paper(this, paper);
    novel_view_->set_background(paper);
}

void main_window::populate_recent_files_menu()
{
    const QVariantList recent_files = settings_manager_->get_recent_files();
    if (!recent_files_menu_->isEmpty() && recent_files == shown_recent_files_)
    {
        return;
    }
    shown_recent_files_ = recent_files;
    recent_files_menu_->clear();
    if (recent_files.isEmpty())
    {
        recent_files_menu_->addAction("（无最近文件）")->setEnabled(false);
    }
    for (const QVariant& file_variant : recent_files)
    {
        const QVariantMap file_info = file_variant.toMap();
        const QString file_path = file_info.value("filePath").toString();
        QAction* action = recent_files_menu_->addAction(plain_menu_text(txtreader::encoding::repair_file_name(QFileInfo(file_path).fileName())));
        action->setToolTip(plain_tool_tip(file_path));
        connect(action, &QAction::triggered, this, [this, file_info]() { emit open_recent_file_triggered(file_info); });
    }
    recent_files_menu_->addSeparator();
    QAction* clear_action = recent_files_menu_->addAction("清空列表");
    clear_action->setEnabled(!recent_files.isEmpty());
    connect(clear_action, &QAction::triggered, this, [this, count = recent_files.size()]()
    {
        if (confirm_clear_recent(this, count))
        {
            emit clear_recent_files_triggered();
        }
    });
}

void main_window::on_select_font_dialog()
{
    if (const auto font = choose_font(this, "选择字体", settings_manager_->get_font()))
    {
        settings_manager_->set_font(*font);
    }
}

void main_window::apply_reading_style() { novel_view_->set_reading_style(settings_manager_->get_reading_style()); }

void main_window::set_reading_actions_enabled(bool enabled)
{
    toggle_list_action_->setEnabled(enabled);
    search_action_->setEnabled(enabled);
    search_input_->setEnabled(enabled);
    scroll_action_->setEnabled(enabled);
    update_reading_timers();
    dynamic_background_action_->setEnabled(enabled);
    switch_background_action_->setEnabled(enabled && !dynamic_background_action_->isChecked());
    for (QAction* action : std::as_const(motion_actions_))
    {
        action->setEnabled(enabled);
    }
}

void main_window::set_status_message(const QString& chapter_text, const QString& progress_text)
{
    displayed_position_ = {};
    status_bar_->clear_notice();
    status_bar_->set_chapter(chapter_text);
    status_bar_->set_progress(progress_text);
}

void main_window::show_search_notice(const QString& message, int timeout)
{
    status_bar_->show_notice(message, timeout, reading_status_bar::notice::search);
}

void main_window::clear_search_notice() { status_bar_->clear_search_notice(); }

void main_window::show_transient_status_message(const QString& message, int timeout) { status_bar_->show_notice(message, timeout); }

void main_window::clear_novel_view() { novel_view_->clear_content(); }

void main_window::append_chapter_to_view(int chapter_index, const txtreader::parser::ChapterText& content)
{
    novel_view_->append_chapter_content(chapter_index, content, app_state_->chapters()[chapter_index].has_heading);
    update_progress_status();
}

void main_window::prepend_chapter_to_view(int chapter_index, const txtreader::parser::ChapterText& content)
{
    novel_view_->prepend_chapter_content(chapter_index, content, app_state_->chapters()[chapter_index].has_heading);
}

bool main_window::scroll_to_top(const txtreader::parser::ChapterPosition& position, int line_inset)
{
    return novel_view_->scroll_to_top(position, line_inset);
}

bool main_window::scroll_to_center(const txtreader::parser::ChapterPosition& position) { return novel_view_->scroll_to_center(position); }

void main_window::set_search_highlight(const QString& keyword, const txtreader::parser::ChapterPosition& current_match)
{
    novel_view_->set_search_highlight(keyword, current_match);
}

int main_window::first_displayed_chapter_index() const { return novel_view_->first_displayed_chapter_index(); }

int main_window::last_displayed_chapter_index() const { return novel_view_->last_displayed_chapter_index(); }

bool main_window::is_chapter_displayed(int chapter_index) const { return novel_view_->is_chapter_displayed(chapter_index); }

bool main_window::needs_next_chapter() const { return novel_view_->needs_next_chapter(); }

txtreader::parser::ChapterPosition main_window::reading_position(int* line_inset) const { return novel_view_->reading_position(line_inset); }

void main_window::on_app_state_cleared()
{
    auto_save_timer_->stop();
    sidebar_->set_chapters(0, {});
    sidebar_->show_page(reading_sidebar::page::chapters);
    novel_view_->clear_content();
    search_input_->clear();
    scroll_action_->setChecked(false);
    setWindowTitle(kApplicationTitle);    // 解析成功后才换成新书名
    set_reading_actions_enabled(false);
}

void main_window::on_app_state_chapters_loaded()
{
    setWindowTitle(txtreader::encoding::repair_file_name(QFileInfo(app_state_->file_path()).completeBaseName()));
    sidebar_->set_chapters(app_state_->total_chapters(), [chapters = app_state_->chapters()](int row) -> sidebar_entry
    {
        const QString& title = chapters[row].title;
        return {title, title};
    });
    set_reading_actions_enabled(true);
    novel_view_->setFocus();
}

void main_window::on_app_state_current_chapter_index_changed(int index) { sidebar_->set_current_chapter(index); }

void main_window::update_progress_status()
{
    const auto position = novel_view_->reading_position();
    if (position == displayed_position_ || !position.is_valid() || position.chapter_index >= app_state_->total_chapters())
    {
        return;
    }

    if (displayed_position_.chapter_index != position.chapter_index)
    {
        status_bar_->set_chapter(app_state_->chapters()[position.chapter_index].title);
    }
    if (!auto_save_timer_->isActive() && isVisible() && !isMinimized())
    {
        auto_save_timer_->start();
    }
    displayed_position_ = position;
    status_bar_->set_progress("进度: " + progress_text(app_state_->to_text_offset(position)));
    app_state_->set_current_chapter_index(position.chapter_index);
}

QString main_window::progress_text(qsizetype text_offset) const
{
    const double progress = static_cast<double>(text_offset) * 100.0 / static_cast<double>(app_state_->text_length());
    return QString("%1%").arg(progress, 0, 'f', 2);
}

void main_window::on_app_state_bookmarks_changed()
{
    const auto entry = [this](int row) -> sidebar_entry
    {
        const qsizetype offset = app_state_->bookmarks()[row];
        const auto position = txtreader::parser::locate(app_state_->chapters(), offset);
        const QString title = app_state_->chapters()[position.chapter_index].title;
        QString excerpt = txtreader::parser::excerpt(app_state_->text(), offset);
        if (excerpt == title)
        {
            excerpt = "本章开头";
        }
        return {title + "\n" + excerpt, title + "\n" + excerpt + "\n" + progress_text(offset)};
    };
    sidebar_->set_bookmarks(static_cast<int>(app_state_->bookmarks().size()), entry);
}

void main_window::on_app_state_search_results_changed(bool extended)
{
    const int total = app_state_->total_search_results();
    if (extended)
    {
        sidebar_->extend_search_results(total);
        on_app_state_current_search_result_changed(app_state_->current_search_result_index());
        return;
    }

    const auto entry = [this](int row) -> sidebar_entry
    {
        const auto match = app_state_->search_result(row);
        const qsizetype offset = app_state_->to_text_offset(match);
        const QString excerpt = txtreader::parser::excerpt(app_state_->text(), offset, kSearchExcerptLeading);
        return {excerpt, app_state_->chapters()[match.chapter_index].title + "\n" + excerpt};
    };
    const bool has_results = total > 0;
    sidebar_->set_search_results(total, entry);
    find_prev_action_->setEnabled(has_results);
    find_next_action_->setEnabled(has_results);
    on_app_state_current_search_result_changed(app_state_->current_search_result_index());
    if (!app_state_->search_keyword().isEmpty())
    {
        sidebar_->show_page(reading_sidebar::page::search_results);
    }
    else if (sidebar_->current_page() == reading_sidebar::page::search_results)
    {
        sidebar_->show_page(reading_sidebar::page::chapters);
    }
    if (!has_results)
    {
        novel_view_->clear_search();
    }
}

void main_window::on_app_state_current_search_result_changed(int index)
{
    const int total = app_state_->total_search_results();
    tools_->set_search_position(index + 1, total);
    status_bar_->set_search_position(index + 1, total);
    sidebar_->set_current_search_result(index);
}

void main_window::show_reading_menu(const QPoint& global_position, const txtreader::parser::TextLine& line)
{
    QMenu menu(this);
    menu.addAction("复制", novel_view_, &novel_view::copy_selection)->setEnabled(novel_view_->has_selected_text());
    menu.addSeparator();
    menu.addAction(app_state_->find_bookmark(line) == -1 ? "添加书签" : "删除书签", this, [this, line]() { emit bookmark_toggled(line); });
    menu.addAction("书签列表", this, &main_window::show_bookmarks);
    menu.exec(global_position);
}

void main_window::show_bookmarks()
{
    sidebar_->show();
    sidebar_->show_page(reading_sidebar::page::bookmarks);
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
