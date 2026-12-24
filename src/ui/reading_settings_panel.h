#ifndef TXTREADER_READING_SETTINGS_PANEL_H
#define TXTREADER_READING_SETTINGS_PANEL_H

#include <QFrame>

class QButtonGroup;
class QCheckBox;
class QDoubleSpinBox;
class QPushButton;
class QSpinBox;
class settings_manager;

// 弹出式阅读设置，改动立即写入 settings_manager。
class reading_settings_panel : public QFrame
{
    Q_OBJECT

   public:
    reading_settings_panel(settings_manager* settings, QWidget* parent);

    void popup_below(const QWidget* anchor);
    void set_dynamic_background(bool enabled);

   signals:
    void font_dialog_requested();
    void theme_picked(const QString& theme_id);
    void dynamic_background_toggled(bool enabled);

   private:
    void setup_ui();
    void load_settings();

    settings_manager* settings_;
    QPushButton* font_button_;
    QDoubleSpinBox* font_size_;
    QDoubleSpinBox* line_spacing_;
    QDoubleSpinBox* letter_spacing_;
    QSpinBox* max_chars_;
    QSpinBox* scroll_speed_;
    QButtonGroup* theme_buttons_;
    QCheckBox* dynamic_background_;
};

#endif    // TXTREADER_READING_SETTINGS_PANEL_H
