#include "title_bar.h"

#include <QHBoxLayout>
#include <QLabel>
#include <QMouseEvent>
#include <QPainter>
#include <QStyle>
#include <QToolButton>
#include <QWindow>

#include "application_theme.h"

// 小于系统的拖放阈值，窗口几乎立即跟手；又能容忍双击时的轻微抖动。
static constexpr int kDragDistance = 3;

enum class window_glyph
{
    minimize,
    maximize,
    close,
};

class window_button : public QToolButton
{
   public:
    window_button(window_glyph glyph, const QString& object_name, const QString& description) : glyph_(glyph)
    {
        setObjectName(object_name);
        set_description(description);
        setFocusPolicy(Qt::NoFocus);
    }

    void set_description(const QString& description)
    {
        setToolTip(description);
        setAccessibleName(description);
    }

   protected:
    void paintEvent(QPaintEvent* event) override
    {
        QToolButton::paintEvent(event);
        QPainter painter(this);
        const int pen_width = application_theme().title_bar.glyph_width;
        const bool closing = glyph_ == window_glyph::close && underMouse();
        painter.setPen(QPen(closing ? QColor(Qt::white) : palette().color(QPalette::ButtonText), pen_width));
        const QRect box((width() - 10) / 2, (height() - 10) / 2, 10, 10);
        switch (glyph_)
        {
            case window_glyph::minimize:
                if (pen_width == 1)
                {
                    painter.drawLine(box.left(), box.center().y(), box.right() + 1, box.center().y());
                }
                else
                {
                    painter.drawLine(box.left(), box.bottom(), box.right() - 2, box.bottom());
                }
                break;
            case window_glyph::maximize:
                if (window()->isMaximized())
                {
                    painter.drawRect(box.adjusted(0, 4, -4, 0));
                    painter.drawLine(box.left() + 4, box.top() + 1, box.right(), box.top() + 1);
                    painter.drawLine(box.right(), box.top() + 1, box.right(), box.bottom() - 4);
                }
                else
                {
                    painter.drawRect(box);
                }
                break;
            case window_glyph::close:
                painter.setRenderHint(QPainter::Antialiasing);
                painter.drawLine(box.topLeft(), box.bottomRight() + QPoint(1, 1));
                painter.drawLine(box.topRight() + QPoint(1, 0), box.bottomLeft() + QPoint(0, 1));
                break;
        }
    }

   private:
    window_glyph glyph_;
};

title_bar::title_bar(QWidget* window, title_bar_buttons buttons) : QWidget(window)
{
    setObjectName("titleBar");
    setAttribute(Qt::WA_StyledBackground);

    title_ = new QLabel();
    title_->setObjectName("windowTitle");
    QFont title_font = title_->font();
    title_font.setBold(true);
    title_->setFont(title_font);
    title_->setTextFormat(Qt::PlainText);

    auto* row = new QHBoxLayout(this);
    row->addWidget(title_, 1);

    if (buttons == title_bar_buttons::all)
    {
        auto* minimize = new window_button(window_glyph::minimize, "windowMinimize", "最小化");
        maximize_ = new window_button(window_glyph::maximize, "windowMaximize", "最大化");
        buttons_ = {minimize, maximize_};
        connect(minimize, &QToolButton::clicked, window, &QWidget::showMinimized);
        connect(maximize_, &QToolButton::clicked, this, &title_bar::toggle_maximized);
    }
    auto* close = new window_button(window_glyph::close, "windowClose", "关闭");
    buttons_.append(close);
    for (window_button* button : std::as_const(buttons_))
    {
        row->addWidget(button);
    }
    connect(close, &QToolButton::clicked, window, &QWidget::close);
    refresh();
}

void title_bar::refresh()
{
    const title_bar_style& style = application_theme().title_bar;
    setFixedHeight(style.height);
    layout()->setContentsMargins(12, 0, style.button_margin, 0);
    layout()->setSpacing(style.button_spacing);
    for (window_button* button : std::as_const(buttons_))
    {
        button->setFixedSize(style.button_size);
    }

    title_->setText(window()->windowTitle());
    if (maximize_ != nullptr)
    {
        maximize_->set_description(window()->isMaximized() ? "还原" : "最大化");
        maximize_->update();
    }

    const bool active = window()->isActiveWindow();
    if (property("active") != QVariant(active))
    {
        setProperty("active", active);
        // 样式表里的属性选择器只在重新 polish 时求值
        QList<QWidget*> widgets = findChildren<QWidget*>();
        widgets.prepend(this);
        for (QWidget* widget : widgets)
        {
            widget->style()->unpolish(widget);
            widget->style()->polish(widget);
        }
    }
}

void title_bar::mousePressEvent(QMouseEvent* event)
{
    pressed_ = event->button() == Qt::LeftButton;
    press_position_ = event->pos();
}

void title_bar::mouseMoveEvent(QMouseEvent* event)
{
    // 拖动一段距离后才移动窗口，否则窗口管理器会抢走双击
    if (pressed_ && (event->pos() - press_position_).manhattanLength() >= kDragDistance)
    {
        pressed_ = false;
        window()->windowHandle()->startSystemMove();
    }
}

void title_bar::mouseDoubleClickEvent(QMouseEvent* event)
{
    pressed_ = false;
    if (event->button() == Qt::LeftButton && maximize_ != nullptr)
    {
        toggle_maximized();
    }
}

void title_bar::toggle_maximized() { window()->setWindowState(window()->windowState() ^ Qt::WindowMaximized); }
