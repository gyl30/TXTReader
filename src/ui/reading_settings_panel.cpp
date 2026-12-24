#include "reading_settings_panel.h"

#include <QButtonGroup>
#include <QCheckBox>
#include <QDoubleSpinBox>
#include <QFormLayout>
#include <QGridLayout>
#include <QPushButton>
#include <QScreen>
#include <QSignalBlocker>
#include <QSpinBox>
#include <QToolButton>

#include "reading_theme.h"
#include "../../settings_manager.h"

static constexpr int kThemeColumns = 4;

static QDoubleSpinBox* make_spin(double min, double max, double step, int decimals, const QString& suffix)
{
    auto* spin = new QDoubleSpinBox();
    spin->setRange(min, max);
    spin->setSingleStep(step);
    spin->setDecimals(decimals);
    spin->setSuffix(suffix);
    return spin;
}

static QSpinBox* make_spin(int min, int max, int step, const QString& suffix)
{
    auto* spin = new QSpinBox();
    spin->setRange(min, max);
    spin->setSingleStep(step);
    spin->setSuffix(suffix);
    return spin;
}

static QToolButton* make_theme_button(const reading_theme& theme)
{
    auto* button = new QToolButton();
    button->setText(theme.name);
    button->setCheckable(true);
    button->setMinimumSize(56, 32);
    button->setStyleSheet(QString("QToolButton { background: %1; color: %2; border: 1px solid %3; border-radius: 4px; }"
                                  "QToolButton:checked, QToolButton:focus { border: 2px solid %4; }")
                              .arg(theme.background.name(), theme.text.name(), theme.muted_text.name(), theme.accent.name()));
    return button;
}

reading_settings_panel::reading_settings_panel(settings_manager* settings, QWidget* parent) : QFrame(parent, Qt::Popup), settings_(settings)
{
    setObjectName("readingSettingsPanel");
    setFrameShape(QFrame::StyledPanel);
    setAutoFillBackground(true);
    setup_ui();
}

void reading_settings_panel::setup_ui()
{
    font_button_ = new QPushButton();
    font_size_ = make_spin(8.0, 200.0, 2.0, 0, " 磅");
    line_spacing_ = make_spin(0.5, 5.0, 0.1, 1, " 倍");
    letter_spacing_ = make_spin(0.0, 50.0, 0.5, 1, " 像素");
    max_chars_ = make_spin(10, 100, 5, " 字");
    scroll_speed_ = make_spin(5, 300, 5, " 像素/秒");
    dynamic_background_ = new QCheckBox("动态背景");

    for (QWidget* field : std::initializer_list<QWidget*>{font_button_, font_size_, line_spacing_, letter_spacing_, max_chars_, scroll_speed_})
    {
        field->setMinimumHeight(28);
    }

    theme_buttons_ = new QButtonGroup(this);
    auto* theme_grid = new QGridLayout();
    theme_grid->setSpacing(8);
    const auto& themes = reading_themes();
    for (int i = 0; i < themes.size(); ++i)
    {
        QToolButton* button = make_theme_button(themes[i]);
        theme_buttons_->addButton(button, i);
        theme_grid->addWidget(button, i / kThemeColumns, i % kThemeColumns);
    }

    auto* form = new QFormLayout(this);
    form->setContentsMargins(16, 16, 16, 16);
    form->setHorizontalSpacing(16);
    form->setVerticalSpacing(10);
    form->addRow("字体", font_button_);
    form->addRow("字号", font_size_);
    form->addRow("行距", line_spacing_);
    form->addRow("字距", letter_spacing_);
    form->addRow("每行最多", max_chars_);
    form->addRow("滚动速度", scroll_speed_);
    form->addRow("主题", theme_grid);
    form->addRow(QString(), dynamic_background_);

    connect(font_button_,
            &QPushButton::clicked,
            this,
            [this]()
            {
                hide();
                emit font_dialog_requested();
            });
    connect(font_size_,
            qOverload<double>(&QDoubleSpinBox::valueChanged),
            this,
            [this](double size)
            {
                QFont font = settings_->get_font();
                font.setPointSizeF(size);
                settings_->set_font(font);
            });
    connect(line_spacing_, qOverload<double>(&QDoubleSpinBox::valueChanged), settings_, &settings_manager::set_line_spacing);
    connect(letter_spacing_, qOverload<double>(&QDoubleSpinBox::valueChanged), settings_, &settings_manager::set_letter_spacing);
    connect(max_chars_, qOverload<int>(&QSpinBox::valueChanged), settings_, &settings_manager::set_max_chars_per_line);
    connect(scroll_speed_,
            qOverload<int>(&QSpinBox::valueChanged),
            this,
            [this](int pixels_per_second) { settings_->set_auto_scroll_speed(qRound(1000.0 / pixels_per_second)); });
    connect(theme_buttons_, &QButtonGroup::idClicked, this, [this](int id) { emit theme_picked(reading_themes()[id].id); });
    connect(dynamic_background_, &QCheckBox::toggled, this, &reading_settings_panel::dynamic_background_toggled);
}

void reading_settings_panel::load_settings()
{
    const QSignalBlocker blockers[] = {QSignalBlocker(font_size_),
                                       QSignalBlocker(line_spacing_),
                                       QSignalBlocker(letter_spacing_),
                                       QSignalBlocker(max_chars_),
                                       QSignalBlocker(scroll_speed_)};

    const reading_style style = settings_->get_reading_style();
    font_button_->setText(style.font.family());
    font_size_->setValue(style.font.pointSizeF());
    line_spacing_->setValue(style.line_spacing);
    letter_spacing_->setValue(style.letter_spacing);
    max_chars_->setValue(style.max_chars_per_line);
    scroll_speed_->setValue(qRound(1000.0 / settings_->get_auto_scroll_speed()));

    const auto& themes = reading_themes();
    for (int i = 0; i < themes.size(); ++i)
    {
        if (themes[i].id == settings_->get_theme_id())
        {
            theme_buttons_->button(i)->setChecked(true);
        }
    }
}

void reading_settings_panel::set_dynamic_background(bool enabled)
{
    const QSignalBlocker blocker(dynamic_background_);
    dynamic_background_->setChecked(enabled);
}

void reading_settings_panel::popup_below(const QWidget* anchor)
{
    load_settings();
    adjustSize();

    const QRect available = anchor->screen()->availableGeometry();
    const QPoint below = anchor->mapToGlobal(QPoint(anchor->width() - width(), anchor->height()));
    move(qBound(available.left(), below.x(), qMax(available.left(), available.right() - width())),
         qBound(available.top(), below.y(), qMax(available.top(), available.bottom() - height())));
    show();
}
