#include "title_bar.h"

#include <algorithm>
#include <memory>

#include <QHBoxLayout>
#include <QLabel>
#include <QMouseEvent>
#include <QPainter>
#include <QStyle>
#include <QToolButton>

#include "current_theme.h"
#include "window_chrome.h"

// 小于系统的拖放阈值，窗口几乎立即跟手；又能容忍双击时的轻微抖动。
static constexpr int kDragDistance = 3;
static constexpr int kMaximumTitleHint = 200;
static constexpr int kIconSize = 16;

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
        const title_bar_style& style = current_theme().title_bar;
        const bool lights = style.buttons == window_button_style::lights;
        if (lights && !group_hovered())
        {
            return;
        }
        QPainter painter(this);
        const bool closing = !lights && glyph_ == window_glyph::close && underMouse();
        painter.setPen(QPen(closing ? QColor(Qt::white) : palette().color(QPalette::ButtonText), style.glyph_width));
        const QRect box((width() - style.glyph_size) / 2, (height() - style.glyph_size) / 2, style.glyph_size, style.glyph_size);
        switch (glyph_)
        {
            case window_glyph::minimize:
                if (style.glyph_width == 1)
                {
                    painter.drawLine(box.left(), box.center().y(), box.right() + 1, box.center().y());
                }
                else
                {
                    painter.drawLine(box.left(), box.bottom(), box.right() - 2, box.bottom());
                }
                break;
            case window_glyph::maximize:
                if (lights)
                {
                    painter.drawLine(box.left(), box.center().y(), box.right() + 1, box.center().y());
                    painter.drawLine(box.center().x(), box.top(), box.center().x(), box.bottom() + 1);
                }
                else if (window()->isMaximized())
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

    void enterEvent(QEnterEvent* event) override
    {
        QToolButton::enterEvent(event);
        update_group();
    }

    void leaveEvent(QEvent* event) override
    {
        QToolButton::leaveEvent(event);
        update_group();
    }

   private:
    [[nodiscard]] QList<window_button*> group() const
    {
        QList<window_button*> buttons;
        for (QObject* sibling : parent()->children())
        {
            if (auto* button = dynamic_cast<window_button*>(sibling))
            {
                buttons.append(button);
            }
        }
        return buttons;
    }

    [[nodiscard]] bool group_hovered() const
    {
        const auto buttons = group();
        return std::any_of(buttons.begin(), buttons.end(), [](const window_button* button) { return button->underMouse(); });
    }

    void update_group() const
    {
        for (window_button* button : group())
        {
            button->update();
        }
    }

    window_glyph glyph_;
};

// 放不下时末尾显示省略号，书名再长也不会撑宽窗口。
class title_label : public QLabel
{
   public:
    [[nodiscard]] QSize minimumSizeHint() const override
    {
        const QSize hint = QLabel::minimumSizeHint();
        return {qMin(hint.width(), kMaximumTitleHint), hint.height()};
    }

   protected:
    void paintEvent(QPaintEvent* event) override
    {
        Q_UNUSED(event);
        QPainter painter(this);
        painter.setPen(palette().color(QPalette::WindowText));
        painter.drawText(contentsRect(), static_cast<int>(alignment()) | Qt::TextSingleLine, fontMetrics().elidedText(text(), Qt::ElideRight, contentsRect().width()));
    }
};

title_bar::title_bar(QWidget* window, title_bar_buttons buttons) : QWidget(window)
{
    setObjectName("titleBar");
    setAttribute(Qt::WA_StyledBackground);

    icon_ = new QLabel(this);
    icon_->setObjectName("windowIcon");
    icon_->hide();
    title_ = new title_label();
    title_->setObjectName("windowTitle");
    QFont title_font = title_->font();
    title_font.setBold(true);
    title_->setFont(title_font);
    title_->setTextFormat(Qt::PlainText);
    title_->setText(window->windowTitle());
    connect(window, &QWidget::windowTitleChanged, title_, &QLabel::setText);

    auto* row = new QHBoxLayout(this);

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
    arrange(*row);
    connect(close, &QToolButton::clicked, window, &QWidget::close);
    refresh();
}

void title_bar::arrange(QHBoxLayout& row)
{
    const title_bar_style& style = current_theme().title_bar;
    const bool lights = style.buttons == window_button_style::lights;
    row.setContentsMargins(lights ? style.button_margin : 12, 0, style.button_margin, 0);
    row.setSpacing(style.button_spacing);
    if (row.count() > 0 && arranged_buttons_ == style.buttons)
    {
        return;
    }
    arranged_buttons_ = style.buttons;
    while (const std::unique_ptr<QLayoutItem> item{row.takeAt(0)})
    {
    }
    title_->setAlignment(lights ? Qt::AlignCenter : Qt::AlignLeft | Qt::AlignVCenter);
    if (!lights)
    {
        row.addWidget(icon_);
        row.addWidget(title_, 1);
        for (window_button* button : std::as_const(buttons_))
        {
            row.addWidget(button);
        }
        return;
    }
    // 关闭按钮在最左边；右侧留出同样的宽度，标题才会居中
    QList<window_button*> ordered = buttons_;
    ordered.prepend(ordered.takeLast());
    for (window_button* button : std::as_const(ordered))
    {
        row.addWidget(button);
    }
    row.addWidget(title_, 1);
    const int count = static_cast<int>(ordered.size());
    row.addSpacing((count * style.button_size.width()) + ((count - 1) * style.button_spacing));
}

void title_bar::refresh()
{
    const title_bar_style& style = current_theme().title_bar;
    setFixedHeight(style.height);
    arrange(*static_cast<QHBoxLayout*>(layout()));
    for (window_button* button : std::as_const(buttons_))
    {
        button->setFixedSize(style.button_size);
    }

    icon_->setVisible(style.show_icon && maximize_ != nullptr);
    if (!icon_->isHidden())
    {
        const QIcon icon = window()->windowIcon();
        const auto key = qMakePair(icon.cacheKey(), devicePixelRatioF());
        auto* pixmap = title_icons_.object(key);
        if (!pixmap)
        {
            pixmap = new QPixmap(icon.pixmap(QSize(kIconSize, kIconSize), devicePixelRatioF()));
            title_icons_.insert(key, pixmap);
        }
        icon_->setPixmap(*pixmap);
    }
    title_->setIndent(icon_->isHidden() ? 0 : 4);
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
        window_chrome::start_system_drag(window()->windowHandle(), *event);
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
