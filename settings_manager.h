#ifndef TXTREADER_SETTINGS_MANAGER_H
#define TXTREADER_SETTINGS_MANAGER_H

#include <QObject>
#include <QFont>
#include <QColor>
#include <QVariantList>

#include "novel_manager.h"

class settings_manager : public QObject
{
    Q_OBJECT

   public:
    explicit settings_manager(QObject* parent = nullptr);

    void save_progress(const QString& file_path, qsizetype text_offset);
    saved_progress load_progress(const QString& file_path) const;

    void update_recent_files(const QString& file_path);
    QVariantList get_recent_files() const;
    void remove_recent_file(const QString& file_path);
    void clear_recent_files();

    void set_chapter_regex(const QString& regex);
    QString get_chapter_regex() const;

    QFont get_font() const;
    void set_font(const QFont& font);

    qreal get_line_spacing() const;
    void set_line_spacing(qreal spacing);

    qreal get_letter_spacing() const;
    void set_letter_spacing(qreal spacing);

    int get_auto_scroll_speed() const;
    void set_auto_scroll_speed(int speed);

   signals:
    void auto_scroll_speed_changed(int speed);
    void font_changed(const QFont& font);
    void spacing_changed(qreal line_spacing, qreal letter_spacing);

   private:
    static QString upgrade_regex(const QString& regex);
    void load_defaults();

    QFont view_font_;
    qreal line_spacing_;
    qreal letter_spacing_;
    int auto_scroll_speed_;

    QString last_saved_file_path_;
    qsizetype last_saved_text_offset_ = -1;
};

#endif    // TXTREADER_SETTINGS_MANAGER_H
