#include "reading_splitter.h"

#include <QPainter>
#include <QStyle>
#include <QTimer>
#include <QWindow>

namespace
{
class reading_handle final : public QSplitterHandle
{
   public:
    explicit reading_handle(QSplitter* parent) : QSplitterHandle(Qt::Horizontal, parent)
    {
        timer_.setInterval(300);
        connect(&timer_,
                &QTimer::timeout,
                this,
                [this]()
                {
                    offset_ = (offset_ + 2) % qMax(height(), 1);
                    update();
                });
    }

   protected:
    void showEvent(QShowEvent* event) override
    {
        QSplitterHandle::showEvent(event);
        if (QWindow* handle = window()->windowHandle())
        {
            handle->installEventFilter(this);
        }
        update_animation();
    }

    void hideEvent(QHideEvent* event) override
    {
        timer_.stop();
        QSplitterHandle::hideEvent(event);
    }

    bool eventFilter(QObject* watched, QEvent* event) override
    {
        if (event->type() == QEvent::Expose)
        {
            update_animation();
        }
        return QSplitterHandle::eventFilter(watched, event);
    }

    void paintEvent(QPaintEvent*) override
    {
        QLinearGradient gradient(0, -offset_, 0, height() - offset_);
        gradient.setSpread(QGradient::RepeatSpread);
        gradient.setStops({{0.00, QColor(255, 128, 128, 150)},
                           {0.14, QColor(255, 200, 128, 150)},
                           {0.28, QColor(255, 255, 128, 150)},
                           {0.42, QColor(128, 255, 128, 150)},
                           {0.57, QColor(128, 200, 255, 150)},
                           {0.71, QColor(180, 128, 255, 150)},
                           {0.85, QColor(220, 128, 255, 150)},
                           {1.00, QColor(255, 128, 128, 150)}});
        QPainter painter(this);
        painter.fillRect(rect(), gradient);
    }

   private:
    // 切到其他工作区时控件仍算可见，只有窗口的暴露状态会变
    void update_animation()
    {
        const QWindow* handle = window()->windowHandle();
        const bool exposed = handle != nullptr && handle->isExposed();
        if (!isVisible() || !exposed || !style()->styleHint(QStyle::SH_Widget_Animate, nullptr, this))
        {
            timer_.stop();
        }
        else if (!timer_.isActive())
        {
            timer_.start();
        }
    }

    QTimer timer_;
    int offset_ = 0;
};
}    // namespace

reading_splitter::reading_splitter(QWidget* parent) : QSplitter(Qt::Horizontal, parent)
{
    setObjectName("readingSplitter");
    setHandleWidth(4);
    setChildrenCollapsible(false);
}

QSplitterHandle* reading_splitter::createHandle() { return new reading_handle(this); }
