#ifndef TXTREADER_APP_CONTROLLER_H
#define TXTREADER_APP_CONTROLLER_H

#include <atomic>
#include <memory>
#include <optional>

#include <QDeadlineTimer>
#include <QObject>
#include "main_window.h"
#include "novel_manager.h"
#include "app_state.h"
#include "settings_manager.h"

class QThread;

enum class scroll_alignment
{
    top,
    center
};

struct scroll_target
{
    txtreader::parser::ChapterPosition position;
    scroll_alignment alignment = scroll_alignment::top;
    int line_inset = 0;
};

class app_controller : public QObject
{
    Q_OBJECT

   public:
    explicit app_controller(QObject* parent = nullptr);
    ~app_controller() override;
    void run();

   private slots:
    void on_open_file_triggered();
    void on_open_recent_file_triggered(const QVariantMap& file_info);
    void on_clear_recent_files_triggered();
    void on_chapter_selected(int index);
    void on_regex_dialog_triggered();
    void on_load_next_chapter();
    void on_load_previous_chapter();

    void on_save_progress_requested();
    void on_application_quit();

    void on_search_triggered(const QString& keyword);
    void on_find_next_result_triggered();
    void on_find_previous_result_triggered();

    void on_bookmark_toggled(const txtreader::parser::TextLine& line);
    void remove_bookmark(int index);

    void on_file_loaded(quint64 request_id, const novel_load_result& result);
    void on_search_results_ready(quint64 request_id, const QString& keyword, const search_offsets& offsets, bool complete);

   private:
    void setup_connections();
    void load_new_file(const QString& file_path, const std::optional<QString>& regex = {});
    void go_to(const scroll_target& target);
    void go_to_text_offset(qsizetype text_offset);
    void open_position(const scroll_target& target);
    void settle_pending_target();
    void request_chapter(int chapter_index);
    void display_chapter(int chapter_index);
    void insert_bookmark(qsizetype offset, const QString& notice);
    void undo_bookmark_removal();
    void update_bookmarks(const QList<qsizetype>& bookmarks);
    void move_search_result(int step);
    void navigate_to_search_result(int result_index);

    main_window* main_window_;
    novel_manager* novel_manager_;
    app_state* app_state_;
    settings_manager* settings_manager_;
    QThread* worker_thread_;

    // 每次发出请求都取新编号，回复的编号与当前值不同即已过期。
    quint64 last_request_id_ = 0;
    std::shared_ptr<std::atomic_bool> cancel_load_;
    quint64 load_request_id_ = 0;
    quint64 view_request_id_ = 0;    // 同一次"清空视图后连续加载"共用一个编号
    quint64 search_request_id_ = 0;
    bool search_complete_ = true;
    std::optional<qint64> pending_search_index_;

    QDeadlineTimer bookmark_undo_deadline_;
    qsizetype removed_bookmark_offset_ = 0;

    bool chapter_request_pending_ = false;
    std::optional<scroll_target> pending_target_;    // 内容还不够长、尚未滚动到位的目标
};

#endif    // TXTREADER_APP_CONTROLLER_H
