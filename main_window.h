#ifndef TXTREADER_MAIN_WINDOW_H
#define TXTREADER_MAIN_WINDOW_H

#include <functional>

#include <QColor>
#include <QList>
#include <QMainWindow>
#include <QVariantMap>

#include "app_state.h"
#include "settings_manager.h"
#include "src/ui/reading_theme.h"
#include "tray_icon.h"

class QAction;
class QElapsedTimer;
class QLabel;
class QLineEdit;
class QListWidget;
class QListWidgetItem;
class QMenu;
class QSplitter;
class QStackedWidget;
class QTimer;
class QToolBar;
class novel_view;
class welcome_page;

class main_window : public QMainWindow
{
    Q_OBJECT

   public:
    explicit main_window(app_state* app_state, settings_manager* settings_manager, QWidget* parent = nullptr);
    ~main_window() override;

    void set_status_message(const QString& chapter_text, const QString& progress_text);
    void show_transient_status_message(const QString& message, int timeout = 0);
    void show_welcome_page();
    void clear_novel_view();
    void append_chapter_to_view(int chapter_index, const QString& content);
    void prepend_chapter_to_view(int chapter_index, const QString& content);

    bool scroll_to_top(const txtreader::parser::ChapterPosition& position);
    bool scroll_to_center(const txtreader::parser::ChapterPosition& position);
    void set_search_highlight(const QString& keyword, const txtreader::parser::ChapterPosition& current_match);

    int first_displayed_chapter_index() const;
    int last_displayed_chapter_index() const;
    bool is_chapter_displayed(int chapter_index) const;
    bool needs_next_chapter() const;
    txtreader::parser::ChapterPosition reading_position() const;

   protected:
    void paintEvent(QPaintEvent* event) override;
    void dragEnterEvent(QDragEnterEvent* event) override;
    void dropEvent(QDropEvent* event) override;
    void closeEvent(QCloseEvent* event) override;
    void changeEvent(QEvent* event) override;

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

   private slots:
    void on_chapter_list_item_clicked(QListWidgetItem* item);
    void perform_auto_scroll();
    void on_auto_scroll_toggled(bool enabled);
    void on_dynamic_background_toggled(bool enabled);
    void switch_to_next_theme();
    void change_to_next_color_scheme();
    void on_select_font_dialog();
    void toggle_full_screen();
    void focus_search();
    void leave_search();
    void on_escape();

    void on_app_state_cleared();
    void on_app_state_chapters_loaded();
    void on_app_state_current_chapter_index_changed(int index);
    void on_app_state_search_results_changed();

    void on_load_next_chapter_action();
    void on_load_previous_chapter_action();

   private:
    void setup_ui();
    void setup_tool_bar();
    void set_reading_actions_enabled(bool enabled);
    void setup_shortcuts();
    void setup_status_bar();
    void setup_timers();
    void setup_connections();
    void setup_color_schemes();
    QAction* add_window_action(const QString& text, const QKeySequence& shortcut);
    void add_step_action(const QString& text, const std::function<void()>& step);
    void change_font_size(qreal delta);
    void change_line_spacing(qreal delta);
    void change_letter_spacing(qreal delta);
    void populate_recent_files_menu();
    void apply_reading_style();
    void apply_theme();
    void show_reading_page();
    void ensure_chapter_is_visible(int chapter_index);
    void update_progress_status();

    app_state* app_state_;
    settings_manager* settings_manager_;

    QList<QColor> color_schemes_;
    int scheme_index_ = 0;
    QColor current_color_;
    QColor target_color_;
    QElapsedTimer* transition_start_time_;
    QTimer* color_change_timer_;
    QTimer* background_animation_timer_;
    bool is_dynamic_background_ = false;

    QTimer* auto_scroll_timer_;
    QTimer* auto_save_timer_;
    QTimer* sidebar_save_timer_;

    QStackedWidget* pages_;
    welcome_page* welcome_page_;
    QSplitter* splitter_;
    QListWidget* chapter_list_;
    novel_view* novel_view_;

    QToolBar* main_tool_bar_;
    QAction* toggle_list_action_;
    QAction* open_file_action_;
    QAction* recent_files_action_;
    QMenu* recent_files_menu_;
    QLineEdit* search_input_;
    QLabel* search_count_label_;
    QAction* find_prev_action_;
    QAction* find_next_action_;
    QAction* scroll_action_;
    QAction* dynamic_background_action_;
    QAction* switch_theme_action_;
    QList<QAction*> motion_actions_;

    tray_icon* tray_icon_ = nullptr;
    QLabel* status_chapter_label_ = nullptr;
    QLabel* status_progress_label_ = nullptr;
};

#endif    // TXTREADER_MAIN_WINDOW_H
