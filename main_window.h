#ifndef TXTREADER_MAIN_WINDOW_H
#define TXTREADER_MAIN_WINDOW_H

#include <functional>

#include <QColor>
#include <QElapsedTimer>
#include <QList>
#include <QMainWindow>
#include <QVariantMap>

#include "app_state.h"
#include "settings_manager.h"
#include "tray_icon.h"

class QAction;
class QLabel;
class QLineEdit;
class QMenu;
class QSplitter;
class QTimer;
class novel_view;
class reader_toolbar;
class reading_sidebar;
class reading_status_bar;

class main_window : public QMainWindow
{
    Q_OBJECT

   public:
    explicit main_window(app_state* app_state, settings_manager* settings_manager, QWidget* parent = nullptr);

    void set_status_message(const QString& chapter_text, const QString& progress_text);
    void show_search_notice(const QString& message, int timeout = 0);
    void clear_search_notice();
    void show_transient_status_message(const QString& message, int timeout = 0);
    void clear_novel_view();
    void append_chapter_to_view(int chapter_index, const txtreader::parser::ChapterText& content);
    void prepend_chapter_to_view(int chapter_index, const txtreader::parser::ChapterText& content);

    bool scroll_to_top(const txtreader::parser::ChapterPosition& position, int line_inset = 0);
    bool scroll_to_center(const txtreader::parser::ChapterPosition& position);
    void set_search_highlight(const QString& keyword, const txtreader::parser::ChapterPosition& current_match);

    int first_displayed_chapter_index() const;
    int last_displayed_chapter_index() const;
    bool is_chapter_displayed(int chapter_index) const;
    bool needs_next_chapter() const;
    txtreader::parser::ChapterPosition reading_position(int* line_inset = nullptr) const;

   protected:
    void dragEnterEvent(QDragEnterEvent* event) override;
    void dropEvent(QDropEvent* event) override;
    void showEvent(QShowEvent* event) override;
    void hideEvent(QHideEvent* event) override;
    void closeEvent(QCloseEvent* event) override;
    bool event(QEvent* event) override;
    void changeEvent(QEvent* event) override;
    bool eventFilter(QObject* watched, QEvent* event) override;

   signals:
    void open_file_triggered();
    void open_recent_file_triggered(const QVariantMap& file_info);
    void clear_recent_files_triggered();
    void chapter_selected(int index);
    void book_start_triggered();
    void book_end_triggered();
    void regex_dialog_triggered();
    void application_quit_triggered();
    void save_progress_requested();

    void request_load_previous_chapter();
    void request_load_next_chapter();

    void search_triggered(const QString& keyword);
    void find_next_result_triggered();
    void find_previous_result_triggered();
    void search_result_selected(int index);
    void bookmark_toggled(const txtreader::parser::TextLine& line);
    void bookmark_selected(int index);
    void bookmark_removal_requested(int index);
    void bookmark_undo_requested();

   private slots:
    void perform_auto_scroll();
    void on_auto_scroll_toggled(bool enabled);
    void on_dynamic_background_toggled(bool enabled);
    void switch_to_next_theme();
    void switch_to_next_background();
    void on_select_font_dialog();
    void toggle_full_screen();
    void focus_search();
    void submit_search();
    void leave_search();
    void on_escape();

    void on_app_state_cleared();
    void on_app_state_chapters_loaded();
    void on_app_state_current_chapter_index_changed(int index);
    void on_app_state_bookmarks_changed();
    void on_app_state_search_results_changed(bool extended = false);
    void on_app_state_current_search_result_changed(int index);

    void on_load_next_chapter_action();
    void on_load_previous_chapter_action();

   private:
    void setup_ui();
    void setup_tool_bar();
    void set_reading_actions_enabled(bool enabled);
    void setup_shortcuts();
    void setup_status_bar();
    void setup_timers();
    void update_scroll_interval();
    void update_reading_timers();
    void setup_connections();
    QAction* add_window_action(const QString& text, const QKeySequence& shortcut);

    void change_font_size(qreal delta);
    void change_line_spacing(qreal delta);
    void change_letter_spacing(qreal delta);
    void populate_recent_files_menu();
    void apply_reading_style();
    void apply_theme();
    void apply_background();
    void present_appearance();
    void show_bookmarks();
    void show_reading_menu(const QPoint& global_position, const txtreader::parser::TextLine& line);
    [[nodiscard]] QString progress_text(qsizetype text_offset) const;
    void update_progress_status();
    txtreader::parser::ChapterPosition displayed_position_;

    app_state* app_state_;
    settings_manager* settings_manager_;

    QElapsedTimer background_clock_;
    QTimer* background_animation_timer_;

    QTimer* auto_scroll_timer_;
    int scroll_step_ = 1;
    QTimer* auto_save_timer_;
    QTimer* sidebar_save_timer_;

    QSplitter* splitter_;
    reading_sidebar* sidebar_;
    novel_view* novel_view_;

    reader_toolbar* tools_;
    QAction* search_action_;
    QAction* toggle_list_action_;
    QAction* open_file_action_;
    QMenu* recent_files_menu_;
    QVariantList shown_recent_files_;
    QLineEdit* search_input_;
    QLabel* search_feedback_;
    QAction* clear_search_action_;
    QAction* find_prev_action_;
    QAction* find_next_action_;
    QAction* scroll_action_;
    QAction* dynamic_background_action_;
    QAction* switch_background_action_;
    QList<QAction*> motion_actions_;

    tray_icon* tray_icon_ = nullptr;
    reading_status_bar* status_bar_ = nullptr;
};

#endif    // TXTREADER_MAIN_WINDOW_H
