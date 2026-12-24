#include <QThread>
#include <QFileDialog>
#include <QMessageBox>
#include <QInputDialog>
#include <QTimer>
#include <QApplication>
#include "log.h"
#include "app_controller.h"
#include "src/parser/chapter_parser.h"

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
    connect(main_window_, &main_window::regex_dialog_triggered, this, &app_controller::on_regex_dialog_triggered);
    connect(main_window_, &main_window::application_quit_triggered, this, &app_controller::on_application_quit);

    connect(main_window_, &main_window::font_selected, this, &app_controller::on_font_selected);
    connect(main_window_, &main_window::font_size_increase_triggered, this, &app_controller::on_font_size_increase_triggered);
    connect(main_window_, &main_window::font_size_decrease_triggered, this, &app_controller::on_font_size_decrease_triggered);
    connect(main_window_, &main_window::line_spacing_increase_triggered, this, &app_controller::on_line_spacing_increase_triggered);
    connect(main_window_, &main_window::line_spacing_decrease_triggered, this, &app_controller::on_line_spacing_decrease_triggered);
    connect(main_window_, &main_window::letter_spacing_increase_triggered, this, &app_controller::on_letter_spacing_increase_triggered);
    connect(main_window_, &main_window::letter_spacing_decrease_triggered, this, &app_controller::on_letter_spacing_decrease_triggered);

    connect(main_window_, &main_window::auto_scroll_speed_increase_triggered, this, &app_controller::on_auto_scroll_speed_increase_triggered);
    connect(main_window_, &main_window::auto_scroll_speed_decrease_triggered, this, &app_controller::on_auto_scroll_speed_decrease_triggered);

    connect(main_window_, &main_window::save_progress_requested, this, &app_controller::on_save_progress_requested);

    connect(main_window_, &main_window::request_load_next_chapter, this, &app_controller::on_load_next_chapter);
    connect(main_window_, &main_window::request_load_previous_chapter, this, &app_controller::on_load_previous_chapter);

    connect(main_window_, &main_window::search_triggered, this, &app_controller::on_search_triggered);
    connect(main_window_, &main_window::find_next_result_triggered, this, &app_controller::on_find_next_result_triggered);
    connect(main_window_, &main_window::find_previous_result_triggered, this, &app_controller::on_find_previous_result_triggered);

    connect(novel_manager_, &novel_manager::file_loaded, this, &app_controller::on_file_loaded);
    connect(novel_manager_, &novel_manager::chapter_ready, this, &app_controller::on_chapter_ready);
    connect(novel_manager_, &novel_manager::search_finished, this, &app_controller::on_search_finished);

    connect(worker_thread_, &QThread::finished, novel_manager_, &QObject::deleteLater);
}

void app_controller::on_open_file_triggered()
{
    QString file_path = QFileDialog::getOpenFileName(main_window_, "打开小说", "", "Text Files (*.txt)");
    if (!file_path.isEmpty())
    {
        load_new_file(file_path, settings_manager_->get_chapter_regex());
    }
}

void app_controller::on_open_recent_file_triggered(const QVariantMap& file_info)
{
    QString file_path = file_info.value("filePath").toString();
    QString regex = file_info.value("regex").toString();

    if (!QFile::exists(file_path))
    {
        QMessageBox::warning(main_window_, "文件未找到", QString("无法找到文件：\n%1\n\n该记录将被移除。").arg(file_path));
        settings_manager_->remove_recent_file(file_path);
        main_window_->populate_recent_files_menu();
        return;
    }
    load_new_file(file_path, regex);
}

void app_controller::on_clear_recent_files_triggered()
{
    settings_manager_->clear_recent_files();
    LOG_INFO("recent files list cleared.");
}

void app_controller::load_new_file(const QString& file_path, const QString& regex)
{
    if (file_path.isEmpty())
    {
        return;
    }

    // 旧版本可能在配置里留下无效的正则
    const QString regex_error = txtreader::parser::chapter_regex_error(regex);
    const QString usable_regex = regex_error.isEmpty() ? regex : txtreader::parser::default_chapter_regex();
    if (!regex_error.isEmpty())
    {
        LOG_WARN("ignore invalid chapter regex {}: {}", regex.toStdString(), regex_error.toStdString());
    }

    on_save_progress_requested();
    const saved_progress progress = settings_manager_->load_progress(file_path);

    load_request_id_ = view_request_id_ = search_request_id_ = ++last_request_id_;
    pending_target_.reset();
    app_state_->clear();
    app_state_->set_file_path(file_path);
    main_window_->set_status_message(" 正在解析章节...", "");

    settings_manager_->set_chapter_regex(usable_regex);
    settings_manager_->update_recent_files(file_path);

    QMetaObject::invokeMethod(novel_manager_,
                              [manager = novel_manager_, id = load_request_id_, file_path, usable_regex, progress]()
                              { manager->load_file(id, file_path, usable_regex, progress); });
}

void app_controller::on_file_loaded(quint64 request_id, const novel_load_result& result)
{
    if (request_id != load_request_id_)
    {
        return;
    }
    if (!result.error.isEmpty())
    {
        main_window_->set_status_message(" 打开失败: " + result.error, "");
        return;
    }
    if (result.chapters.isEmpty())
    {
        main_window_->set_status_message(" 文件为空", "");
        return;
    }

    app_state_->set_chapters(result.chapters, result.text_length);
    main_window_->show_transient_status_message(QString("找到 %1 个章节。").arg(result.chapters.size()), 3000);
    settings_manager_->save_progress(app_state_->file_path(), result.start_offset);
    open_position({txtreader::parser::locate(result.chapters, result.start_offset), scroll_alignment::top});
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

void app_controller::open_position(const scroll_target& target)
{
    on_save_progress_requested();
    view_request_id_ = ++last_request_id_;
    pending_target_ = target;
    main_window_->clear_novel_view();
    app_state_->set_current_chapter_index(target.position.chapter_index);
    request_chapter(target.position.chapter_index);
}

void app_controller::settle_pending_target()
{
    if (!pending_target_)
    {
        return;
    }
    const scroll_target target = *pending_target_;
    const bool reached =
        target.alignment == scroll_alignment::top ? main_window_->scroll_to_top(target.position) : main_window_->scroll_to_center(target.position);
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
    QMetaObject::invokeMethod(novel_manager_,
                              [manager = novel_manager_, id = view_request_id_, chapter_index]() { manager->fetch_chapter(id, chapter_index); });
}

void app_controller::on_chapter_selected(int index)
{
    if (index >= 0 && index != app_state_->current_chapter_index())
    {
        open_position({{index, 0}, scroll_alignment::top});
    }
}

void app_controller::on_chapter_ready(quint64 request_id, int chapter_index, const QString& content)
{
    if (request_id != view_request_id_)
    {
        return;
    }
    const bool first_chapter = main_window_->last_displayed_chapter_index() < 0;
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
    if (first_chapter || main_window_->needs_next_chapter())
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
    bool ok;
    QString new_regex = QInputDialog::getText(main_window_, "设置章节正则表达式", "正则表达式:", QLineEdit::Normal, old_regex, &ok);
    if (!ok || new_regex.isEmpty() || new_regex == old_regex)
    {
        return;
    }
    const QString regex_error = txtreader::parser::chapter_regex_error(new_regex);
    if (!regex_error.isEmpty())
    {
        QMessageBox::warning(main_window_, "正则表达式无效", QString("%1\n\n原有设置未改变。").arg(regex_error));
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

void app_controller::on_font_selected(const QFont& font) { settings_manager_->set_font(font); }

void app_controller::on_font_size_increase_triggered()
{
    QFont font = settings_manager_->get_font();
    font.setPointSizeF(font.pointSizeF() + 2.0);
    settings_manager_->set_font(font);
}

void app_controller::on_font_size_decrease_triggered()
{
    QFont font = settings_manager_->get_font();
    font.setPointSizeF(qMax(8.0, font.pointSizeF() - 2.0));
    settings_manager_->set_font(font);
}

void app_controller::on_line_spacing_increase_triggered()
{
    qreal spacing = settings_manager_->get_line_spacing();
    settings_manager_->set_line_spacing(spacing + 0.1);
}

void app_controller::on_line_spacing_decrease_triggered()
{
    qreal spacing = settings_manager_->get_line_spacing();
    settings_manager_->set_line_spacing(spacing - 0.1);
}

void app_controller::on_letter_spacing_increase_triggered()
{
    qreal spacing = settings_manager_->get_letter_spacing();
    settings_manager_->set_letter_spacing(spacing + 0.5);
}

void app_controller::on_letter_spacing_decrease_triggered()
{
    qreal spacing = settings_manager_->get_letter_spacing();
    settings_manager_->set_letter_spacing(spacing - 0.5);
}

void app_controller::on_auto_scroll_speed_increase_triggered()
{
    int speed = settings_manager_->get_auto_scroll_speed();
    settings_manager_->set_auto_scroll_speed(speed - 1);
}

void app_controller::on_auto_scroll_speed_decrease_triggered()
{
    int speed = settings_manager_->get_auto_scroll_speed();
    settings_manager_->set_auto_scroll_speed(speed + 1);
}

void app_controller::on_save_progress_requested()
{
    const auto position = main_window_->reading_position();
    // 还没滚动到位时，当前位置不是用户的阅读位置
    if (!position.is_valid() || pending_target_)
    {
        return;
    }
    settings_manager_->save_progress(app_state_->file_path(), app_state_->to_text_offset(position));
}

void app_controller::on_application_quit()
{
    on_save_progress_requested();
    main_window_->hide();
    QApplication::quit();
}

void app_controller::on_search_triggered(const QString& keyword)
{
    search_request_id_ = ++last_request_id_;
    if (keyword.isEmpty())
    {
        app_state_->clear_search_results();
        return;
    }

    main_window_->show_transient_status_message(QString("正在搜索 “%1”...").arg(keyword));
    QMetaObject::invokeMethod(novel_manager_, [manager = novel_manager_, id = search_request_id_, keyword]() { manager->search(id, keyword); });
}

void app_controller::on_search_finished(quint64 request_id, const QString& keyword, const QList<txtreader::parser::ChapterPosition>& matches)
{
    if (request_id != search_request_id_)
    {
        return;
    }
    app_state_->set_search_results(keyword, matches);
    main_window_->show_transient_status_message(QString("找到 %1 个结果").arg(matches.size()), 3000);
    on_find_next_result_triggered();
}

void app_controller::on_find_next_result_triggered()
{
    if (app_state_->total_search_results() == 0)
    {
        return;
    }

    int next_index = app_state_->current_search_result_index() + 1;
    if (next_index >= app_state_->total_search_results())
    {
        next_index = 0;
    }
    navigate_to_search_result(next_index);
}

void app_controller::on_find_previous_result_triggered()
{
    if (app_state_->total_search_results() == 0)
    {
        return;
    }

    int prev_index = app_state_->current_search_result_index() - 1;
    if (prev_index < 0)
    {
        prev_index = app_state_->total_search_results() - 1;
    }
    navigate_to_search_result(prev_index);
}

void app_controller::navigate_to_search_result(int result_index)
{
    app_state_->set_current_search_result_index(result_index);
    const auto match = app_state_->search_results()[result_index];
    main_window_->set_search_highlight(app_state_->search_keyword(), match);
    go_to({match, scroll_alignment::center});
}
