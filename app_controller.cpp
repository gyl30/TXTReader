#include <algorithm>

#include <QThread>
#include <QFileDialog>
#include <QTimer>
#include <QApplication>
#include "log.h"
#include "app_controller.h"
#include "src/parser/chapter_parser.h"
#include "src/ui/dialogs.h"

static constexpr int kBookmarkNoticeDuration = 1500;
static constexpr int kBookmarkUndoDuration = 5000;

app_controller::app_controller(QObject* parent) : QObject(parent)
{
    app_state_ = new app_state(this);
    settings_manager_ = new settings_manager(this);
    main_window_ = new main_window(app_state_, settings_manager_);

    worker_thread_ = new QThread(this);
    novel_manager_ = new novel_manager();
    novel_manager_->moveToThread(worker_thread_);

    setup_connections();

    worker_thread_->start();
}

app_controller::~app_controller()
{
    if (cancel_load_)
    {
        *cancel_load_ = true;
    }
    worker_thread_->quit();
    worker_thread_->wait();
    delete main_window_;
}

void app_controller::run() { main_window_->show(); }

void app_controller::setup_connections()
{
    connect(main_window_, &main_window::open_file_triggered, this, &app_controller::on_open_file_triggered);
    connect(main_window_, &main_window::open_recent_file_triggered, this, &app_controller::on_open_recent_file_triggered);
    connect(main_window_, &main_window::clear_recent_files_triggered, this, &app_controller::on_clear_recent_files_triggered);
    connect(main_window_, &main_window::chapter_selected, this, &app_controller::on_chapter_selected);
    connect(main_window_, &main_window::book_start_triggered, this, [this]() { go_to_text_offset(0); });
    connect(main_window_, &main_window::book_end_triggered, this, [this]() { go_to_text_offset(app_state_->text_length()); });
    connect(main_window_, &main_window::regex_dialog_triggered, this, &app_controller::on_regex_dialog_triggered);
    connect(main_window_, &main_window::application_quit_triggered, this, &app_controller::on_application_quit);

    connect(main_window_, &main_window::save_progress_requested, this, &app_controller::on_save_progress_requested);

    connect(main_window_, &main_window::request_load_next_chapter, this, &app_controller::on_load_next_chapter);
    connect(main_window_, &main_window::request_load_previous_chapter, this, &app_controller::on_load_previous_chapter);

    connect(main_window_, &main_window::search_triggered, this, &app_controller::on_search_triggered);
    connect(main_window_, &main_window::find_next_result_triggered, this, &app_controller::on_find_next_result_triggered);
    connect(main_window_, &main_window::find_previous_result_triggered, this, &app_controller::on_find_previous_result_triggered);

    connect(main_window_, &main_window::search_result_selected, this, &app_controller::navigate_to_search_result);

    connect(main_window_, &main_window::bookmark_toggled, this, &app_controller::on_bookmark_toggled);
    connect(main_window_, &main_window::bookmark_removal_requested, this, &app_controller::remove_bookmark);
    connect(main_window_, &main_window::bookmark_undo_requested, this, &app_controller::undo_bookmark_removal);
    connect(main_window_, &main_window::bookmark_selected, this, [this](int index) { go_to_text_offset(app_state_->bookmarks()[index]); });

    connect(novel_manager_, &novel_manager::file_loaded, this, &app_controller::on_file_loaded);
    connect(novel_manager_, &novel_manager::search_results_ready, this, &app_controller::on_search_results_ready);

    connect(worker_thread_, &QThread::finished, novel_manager_, &QObject::deleteLater);
}

void app_controller::on_open_file_triggered()
{
    QString file_path = QFileDialog::getOpenFileName(main_window_, "打开小说", "", "Text Files (*.txt)");
    if (!file_path.isEmpty())
    {
        load_new_file(file_path);
    }
}

void app_controller::on_open_recent_file_triggered(const QVariantMap& file_info)
{
    QString file_path = file_info.value("filePath").toString();
    QString regex = file_info.value("regex").toString();

    if (!QFile::exists(file_path))
    {
        show_warning(main_window_, "文件未找到", QString("无法找到文件：\n%1\n\n该记录将被移除。").arg(file_path));
        settings_manager_->remove_recent_file(file_path);
        return;
    }
    load_new_file(file_path, regex);
}

void app_controller::on_clear_recent_files_triggered()
{
    settings_manager_->clear_recent_files();
    LOG_INFO("recent files list cleared.");
}

void app_controller::load_new_file(const QString& file_path, const std::optional<QString>& regex)
{
    if (file_path.isEmpty())
    {
        return;
    }

    if (cancel_load_)
    {
        *cancel_load_ = true;
    }
    cancel_load_ = std::make_shared<std::atomic_bool>(false);
    on_save_progress_requested();

    pending_search_index_.reset();
    load_request_id_ = view_request_id_ = search_request_id_ = ++last_request_id_;
    pending_target_.reset();
    app_state_->clear();
    app_state_->set_file_path(file_path);
    main_window_->set_status_message("正在解析章节...", "");

    QMetaObject::invokeMethod(
        novel_manager_,
        [manager = novel_manager_, id = load_request_id_, file_path, regex, cancel = cancel_load_]()
        {
            if (*cancel)
            {
                return;
            }
            const auto settings = settings_manager::prepare_book_open(file_path, regex);
            manager->load_file(id, file_path, settings.chapter_regex, settings.progress, *cancel);
        });
}

void app_controller::on_file_loaded(quint64 request_id, const novel_load_result& result)
{
    if (request_id != load_request_id_)
    {
        return;
    }
    cancel_load_.reset();
    if (!result.error.isEmpty())
    {
        main_window_->set_status_message("打开失败: " + result.error, "");
        return;
    }
    const auto& book = *result.document;
    if (book.chapters.isEmpty())
    {
        main_window_->set_status_message("文件为空", "");
        return;
    }

    // 两份进度同时写入，但路径那份可能停在改名之前，所以内容那份优先。
    const qsizetype saved_offset = settings_manager_->load_content_progress(book.content_id).value_or(result.start_offset);
    const qsizetype start_offset = std::clamp<qsizetype>(saved_offset, 0, book.text.size());

    const int line_inset = settings_manager_->load_line_inset(book.content_id);
    settings_manager_->record_book_opened(app_state_->file_path(), book.content_id, start_offset, line_inset);
    app_state_->set_document(result.document);
    QList<qsizetype> bookmarks = settings_manager_->load_bookmarks(app_state_->file_path(), book.content_id);
    bookmarks.removeIf([&book](qsizetype offset) { return offset >= book.text.size(); });    // 文件变短后，有些书签的位置已不存在
    bookmark_undo_deadline_ = {};
    app_state_->set_bookmarks(bookmarks);
    main_window_->show_transient_status_message(QString("找到 %1 个章节").arg(book.chapters.size()), 3000);
    open_position({txtreader::parser::locate(book.chapters, start_offset), scroll_alignment::top, line_inset});
    // 只处理阅读窗口已经排队的绘制，让正文先于 QSettings 的磁盘同步呈现。
    QCoreApplication::sendPostedEvents(main_window_, QEvent::UpdateRequest);
}

void app_controller::go_to(const scroll_target& target)
{
    if (main_window_->is_chapter_displayed(target.position.chapter_index))
    {
        pending_target_ = target;
        settle_pending_target();
    }
    else
    {
        open_position(target);
    }
}

void app_controller::go_to_text_offset(qsizetype text_offset)
{
    if (app_state_->total_chapters() > 0)
    {
        pending_search_index_.reset();
        go_to({txtreader::parser::locate(app_state_->chapters(), text_offset), scroll_alignment::top});
    }
}

void app_controller::open_position(const scroll_target& target)
{
    on_save_progress_requested();
    view_request_id_ = ++last_request_id_;
    pending_target_ = target;
    main_window_->clear_novel_view();
    app_state_->set_current_chapter_index(target.position.chapter_index);
    display_chapter(target.position.chapter_index);
}

void app_controller::settle_pending_target()
{
    if (!pending_target_)
    {
        return;
    }
    const scroll_target target = *pending_target_;
    const bool reached = target.alignment == scroll_alignment::top
                             ? main_window_->scroll_to_top(target.position, target.line_inset)
                             : main_window_->scroll_to_center(target.position);
    if (reached || main_window_->last_displayed_chapter_index() + 1 >= app_state_->total_chapters())
    {
        pending_target_.reset();
    }
    else
    {
        on_load_next_chapter();
    }
}

void app_controller::request_chapter(int chapter_index)
{
    chapter_request_pending_ = true;
    // 一次只补一章，连续短章节不能递归填充整个视口。
    QMetaObject::invokeMethod(this, [this, id = view_request_id_, chapter_index]()
    {
        if (id == view_request_id_)
        {
            display_chapter(chapter_index);
        }
    }, Qt::QueuedConnection);
}

void app_controller::on_chapter_selected(int index)
{
    if (index >= 0 && index < app_state_->total_chapters() && index != app_state_->current_chapter_index())
    {
        pending_search_index_.reset();
        open_position({{index, 0}, scroll_alignment::top});
    }
}

void app_controller::display_chapter(int chapter_index)
{
    const auto content = app_state_->chapter(chapter_index);
    if (chapter_index < main_window_->first_displayed_chapter_index())
    {
        main_window_->prepend_chapter_to_view(chapter_index, content);
    }
    else
    {
        main_window_->append_chapter_to_view(chapter_index, content);
    }
    chapter_request_pending_ = false;

    settle_pending_target();
    if (main_window_->needs_next_chapter())
    {
        on_load_next_chapter();
    }
}

void app_controller::on_load_previous_chapter()
{
    const int first_index = main_window_->first_displayed_chapter_index();
    if (!chapter_request_pending_ && first_index > 0)
    {
        request_chapter(first_index - 1);
    }
}

void app_controller::on_load_next_chapter()
{
    const int last_index = main_window_->last_displayed_chapter_index();
    if (!chapter_request_pending_ && last_index >= 0 && last_index + 1 < app_state_->total_chapters())
    {
        request_chapter(last_index + 1);
    }
}

void app_controller::on_regex_dialog_triggered()
{
    QString old_regex = settings_manager_->get_chapter_regex();
    const QString new_regex = prompt_text(main_window_, "设置章节正则表达式", "正则表达式:", old_regex).value_or(old_regex);
    if (new_regex.isEmpty() || new_regex == old_regex)
    {
        return;
    }
    const QString regex_error = txtreader::parser::chapter_regex_error(new_regex);
    if (!regex_error.isEmpty())
    {
        show_warning(main_window_, "正则表达式无效", QString("%1\n\n原有设置未改变。").arg(regex_error));
        return;
    }
    LOG_INFO("chapter regex changed from {} to {}", old_regex.toStdString(), new_regex.toStdString());
    const QString current_file_path = app_state_->file_path();
    if (!current_file_path.isEmpty())
    {
        LOG_INFO("reloading file {} with new regex", current_file_path.toStdString());
        load_new_file(current_file_path, new_regex);
    }
    else
    {
        settings_manager_->set_chapter_regex(new_regex);
    }
}

void app_controller::on_save_progress_requested()
{
    int line_inset = 0;
    const auto position = main_window_->reading_position(&line_inset);
    // 还没滚动到位时，当前位置不是用户的阅读位置
    if (!position.is_valid() || pending_target_)
    {
        return;
    }
    settings_manager_->save_progress(app_state_->file_path(), app_state_->content_id(), app_state_->to_text_offset(position), line_inset);
}

void app_controller::on_application_quit()
{
    on_save_progress_requested();
    main_window_->hide();
    QApplication::quit();
}

void app_controller::on_search_triggered(const QString& keyword)
{
    if (keyword == app_state_->search_keyword())
    {
        if (app_state_->total_search_results() > 0)
        {
            move_search_result(1);
        }
        else if (!keyword.isEmpty() && search_complete_)
        {
            main_window_->show_search_notice("找到 0 个结果", 3000);
        }
        return;
    }

    pending_search_index_.reset();
    search_complete_ = keyword.isEmpty();
    search_request_id_ = ++last_request_id_;
    app_state_->set_search_results(keyword, {}, false);
    QMetaObject::invokeMethod(novel_manager_, [manager = novel_manager_, id = search_request_id_, keyword]() { manager->search(id, keyword); });
    if (keyword.isEmpty())
    {
        main_window_->clear_search_notice();
        return;
    }

    main_window_->show_search_notice(QString("正在搜索 “%1”...").arg(keyword));
}

void app_controller::on_search_results_ready(quint64 request_id, const QString& keyword, const search_offsets& offsets, bool complete)
{
    if (request_id != search_request_id_)
    {
        return;
    }
    const bool extended = app_state_->total_search_results() > 0;
    search_complete_ = complete;
    app_state_->set_search_results(keyword, offsets, extended);
    if (complete)
    {
        main_window_->show_search_notice(QString("找到 %1 个结果").arg(offsets.size()), 3000);
    }
    if (!extended)
    {
        move_search_result(1);
    }
    else if (pending_search_index_)
    {
        move_search_result(0);
    }
}

void app_controller::on_find_next_result_triggered() { move_search_result(1); }

void app_controller::on_find_previous_result_triggered() { move_search_result(-1); }

void app_controller::move_search_result(int step)
{
    const int count = app_state_->total_search_results();
    if (count == 0)
    {
        return;
    }

    const auto index = pending_search_index_.value_or(app_state_->current_search_result_index()) + step;
    if (!search_complete_ && (index < 0 || index >= count))
    {
        pending_search_index_ = index;
        return;
    }
    navigate_to_search_result(static_cast<int>((index % count + count) % count));
}

void app_controller::on_bookmark_toggled(const txtreader::parser::TextLine& line)
{
    if (!line.start.is_valid() || pending_target_)
    {
        return;
    }
    const int existing = app_state_->find_bookmark(line);
    if (existing != -1)
    {
        remove_bookmark(existing);
        return;
    }
    insert_bookmark(app_state_->to_text_offset(line.start), "已添加书签");
}

void app_controller::insert_bookmark(qsizetype offset, const QString& notice)
{
    bookmark_undo_deadline_ = {};
    QList<qsizetype> bookmarks = app_state_->bookmarks();
    bookmarks.insert(std::lower_bound(bookmarks.begin(), bookmarks.end(), offset), offset);
    update_bookmarks(bookmarks);
    main_window_->show_transient_status_message(notice, kBookmarkNoticeDuration);
}

void app_controller::remove_bookmark(int index)
{
    QList<qsizetype> bookmarks = app_state_->bookmarks();
    if (index < 0 || index >= bookmarks.size())
    {
        return;
    }
    removed_bookmark_offset_ = bookmarks.takeAt(index);
    bookmark_undo_deadline_.setRemainingTime(kBookmarkUndoDuration, Qt::PreciseTimer);
    update_bookmarks(bookmarks);
    const auto shortcut = QKeySequence("Ctrl+Z").toString(QKeySequence::NativeText);
    main_window_->show_transient_status_message(QString("已删除书签，按 %1 撤销").arg(shortcut), kBookmarkUndoDuration);
}

void app_controller::undo_bookmark_removal()
{
    if (!bookmark_undo_deadline_.hasExpired())
    {
        insert_bookmark(removed_bookmark_offset_, "已恢复书签");
    }
}

void app_controller::update_bookmarks(const QList<qsizetype>& bookmarks)
{
    app_state_->set_bookmarks(bookmarks);
    settings_manager_->save_bookmarks(app_state_->file_path(), app_state_->content_id(), bookmarks);
}

void app_controller::navigate_to_search_result(int result_index)
{
    pending_search_index_.reset();
    app_state_->set_current_search_result_index(result_index);
    const auto match = app_state_->search_result(result_index);
    main_window_->set_search_highlight(app_state_->search_keyword(), match);
    go_to({match, scroll_alignment::center});
}
