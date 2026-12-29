#include "reader_toolbar.h"

#include <utility>

#include <QLayout>
#include <QLineEdit>
#include <QResizeEvent>

#include "theme_icons.h"

reader_toolbar::reader_toolbar() : QToolBar("主工具栏")
{
    setMovable(false);
    setIconSize(QSize(24, 18));
    setToolButtonStyle(Qt::ToolButtonTextOnly);
}

void reader_toolbar::add_command(QAction* action, const QString& icon, const QString& checked_icon)
{
    addAction(action);
    commands_.append({action, icon, checked_icon});
}

QAction* reader_toolbar::add_command(const QString& text, const QString& icon)
{
    auto* action = new QAction(text, this);
    add_command(action, icon);
    return action;
}

void reader_toolbar::add_search_field(QLineEdit* field)
{
    field_ = field;
    auto* spacer = new QWidget();
    spacer->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Preferred);
    addWidget(spacer);
    field->setMinimumWidth(80);
    field->setMaximumWidth(150);
    addWidget(field);
}

void reader_toolbar::update_icons()
{
    const QColor color = palette().color(QPalette::ButtonText);
    // 只显示文字时图标不可见，换色推迟到 fit_commands 切回图标时进行。首次仍须加载，测量图标布局时要用。
    const bool hidden = toolButtonStyle() == Qt::ToolButtonTextOnly && icon_color_.isValid();
    if (hidden || icon_color_ == color)
    {
        return;
    }
    icon_color_ = color;
    for (const auto& item : std::as_const(commands_))
    {
        item.action->setIcon(load_toolbar_icon(item.icon, item.checked_icon, color));
    }
}

void reader_toolbar::update_metrics()
{
    ensurePolished();
    update_icons();
    // Qt 的实际尺寸包含平台字体、边距和分隔线。只允许搜索框收缩到最小宽度。
    const int spare = qBound(field_->minimumWidth(), field_->sizeHint().width(), field_->maximumWidth()) - field_->minimumWidth();
    setToolButtonStyle(Qt::ToolButtonTextOnly);
    layout()->invalidate();
    const QSize text = QToolBar::sizeHint();
    text_width_ = text.width() - spare;
    setToolButtonStyle(Qt::ToolButtonIconOnly);
    layout()->invalidate();
    const QSize icons = QToolBar::sizeHint();
    compact_size_ = QSize(icons.width() - spare, qMax(text.height(), icons.height()));
    fit_commands(width());
    updateGeometry();
}

void reader_toolbar::fit_commands(int available_width)
{
    setToolButtonStyle(available_width >= text_width_ ? Qt::ToolButtonTextOnly : Qt::ToolButtonIconOnly);
    update_icons();
}

void reader_toolbar::resizeEvent(QResizeEvent* event)
{
    fit_commands(event->size().width());
    QToolBar::resizeEvent(event);
}

void reader_toolbar::changeEvent(QEvent* event)
{
    QToolBar::changeEvent(event);
    if (text_width_ > 0 && event->type() == QEvent::PaletteChange)
    {
        update_icons();
    }
    if (text_width_ > 0 && event->type() == QEvent::FontChange)
    {
        update_metrics();
    }
}
