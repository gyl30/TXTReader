#ifndef TXTREADER_SETTINGS_MANAGER_H
#define TXTREADER_SETTINGS_MANAGER_H

#include <memory>
#include <optional>

#include <QObject>
#include <QFont>
#include <QColor>
#include <QVariantList>
#include <QSettings>
#include <QElapsedTimer>
#include <QThread>
#include <QTimer>

#include "novel_manager.h"
#include "src/ui/reading_style.h"

struct book_open_settings
{
    saved_progress progress;
    QString chapter_regex;
};

class settings_manager : public QObject
{
    Q_OBJECT

   public:
    explicit settings_manager(QObject* parent = nullptr);
    ~settings_manager() override;

    // 进度按路径和内容各存一份：内容更新后靠路径找回，改名或移动后靠内容找回。
    void save_progress(const QString& file_path, const QString& content_id, qsizetype text_offset, int line_inset = 0);
    static book_open_settings prepare_book_open(const QString& file_path, const std::optional<QString>& requested_regex = {});
    int load_line_inset(const QString& content_id) const;
    std::optional<qsizetype> load_content_progress(const QString& content_id) const;

    // 与进度一样按路径和内容各存一份。
    void save_bookmarks(const QString& file_path, const QString& content_id, const QList<qsizetype>& bookmarks);
    QList<qsizetype> load_bookmarks(const QString& file_path, const QString& content_id) const;

    // 同时记录开书位置和最近文件，移除同一内容已失效的旧路径。
    void record_book_opened(const QString& file_path, const QString& content_id, qsizetype start_offset, int line_inset = 0);
    QVariantList get_recent_files();
    void remove_recent_file(const QString& file_path);
    void clear_recent_files();

    void set_chapter_regex(const QString& regex);
    QString get_chapter_regex();

    QFont get_font() const;
    void set_font(const QFont& font);

    void set_line_spacing(qreal spacing);

    void set_letter_spacing(qreal spacing);

    reading_style get_reading_style() const;

    QString get_theme_id() const;
    void set_theme_id(const QString& theme_id);

    // 每个主题各自记住背景，切到暗色主题时不会沿用浅色背景
    QString get_background_id() const;
    void set_background_id(const QString& background_id);

    int get_sidebar_width() const;
    void set_sidebar_width(int width);

    int get_auto_scroll_speed() const;
    void set_auto_scroll_speed(int speed);

   signals:
    void auto_scroll_speed_changed(int speed);
    void reading_style_changed();
    void theme_changed();
    void background_changed();

   private:
    QSettings& pending_settings();
    void flush_pending();
    bool eventFilter(QObject* watched, QEvent* event) override;
    static QString upgrade_regex(const QString& regex);
    void split_legacy_theme();
    void load_defaults();

    QSettings settings_;
    std::unique_ptr<QSettings> pending_;
    QElapsedTimer batch_age_;
    QTimer sync_timer_;
    QThread writer_;
    QFont view_font_;
    qreal line_spacing_;
    qreal letter_spacing_;
    int max_chars_per_line_;
    QString theme_id_;
    int auto_scroll_speed_;

    QString last_saved_file_path_;
    QString last_saved_content_id_;
    qsizetype last_saved_text_offset_ = -1;
    int last_saved_line_inset_ = 0;
};

#endif    // TXTREADER_SETTINGS_MANAGER_H
