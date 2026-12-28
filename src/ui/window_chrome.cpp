#include "window_chrome.h"

#include <QDialog>
#include <QEvent>
#include <QGuiApplication>
#include <QLayout>
#include <QMainWindow>
#include <QMouseEvent>
#include <QPainter>
#include <QWindow>

#include "current_theme.h"
#include "title_bar.h"

static constexpr int kGripWidth = 6;
static constexpr int kCornerLength = 16;

static Qt::CursorShape resize_cursor(Qt::Edges edges)
{
    if (edges == (Qt::LeftEdge | Qt::TopEdge) || edges == (Qt::RightEdge | Qt::BottomEdge))
    {
        return Qt::SizeFDiagCursor;
    }
    if (edges == (Qt::RightEdge | Qt::TopEdge) || edges == (Qt::LeftEdge | Qt::BottomEdge))
    {
        return Qt::SizeBDiagCursor;
    }
    return (edges & (Qt::LeftEdge | Qt::RightEdge)) ? Qt::SizeHorCursor : Qt::SizeVerCursor;
}

// 窗口的一条边或一个角：外侧画边框，整个区域可拖动缩放。
class window_edge : public QWidget
{
   public:
    window_edge(QWidget* window, Qt::Edges edges) : QWidget(window), edges_(edges) { setCursor(resize_cursor(edges)); }

    void place(const QSize& window_size)
    {
        const bool left = edges_.testFlag(Qt::LeftEdge);
        const bool right = edges_.testFlag(Qt::RightEdge);
        const bool top = edges_.testFlag(Qt::TopEdge);
        const bool bottom = edges_.testFlag(Qt::BottomEdge);
        const bool corner = (left || right) && (top || bottom);
        const int depth = corner ? kCornerLength : kGripWidth;
        const int width = left || right ? depth : window_size.width() - (2 * kCornerLength);
        const int height = top || bottom ? depth : window_size.height() - (2 * kCornerLength);
        const int x = left ? 0 : (right ? window_size.width() - depth : kCornerLength);
        const int y = top ? 0 : (bottom ? window_size.height() - depth : kCornerLength);
        setGeometry(x, y, width, height);
        // 固定大小的对话框只画边框
        setAttribute(Qt::WA_TransparentForMouseEvents, window()->minimumSize() == window()->maximumSize());
        if (corner)
        {
            // L 形，不挡住角内侧的按钮
            const int inner = kCornerLength - kGripWidth;
            setMask(QRegion(left ? 0 : inner, 0, kGripWidth, kCornerLength) | QRegion(0, top ? 0 : inner, kCornerLength, kGripWidth));
        }
        raise();
    }

   protected:
    void paintEvent(QPaintEvent* event) override
    {
        Q_UNUSED(event);
        const app_theme& theme = current_theme();
        const int line = theme.frame.width;
        QRegion border;
        if (edges_.testFlag(Qt::LeftEdge))
        {
            border |= QRect(0, 0, line, height());
        }
        if (edges_.testFlag(Qt::RightEdge))
        {
            border |= QRect(width() - line, 0, line, height());
        }
        if (edges_.testFlag(Qt::TopEdge))
        {
            border |= QRect(0, 0, width(), line);
        }
        if (edges_.testFlag(Qt::BottomEdge))
        {
            border |= QRect(0, height() - line, width(), line);
        }
        QPainter painter(this);
        painter.setClipRegion(border);
        painter.fillRect(rect(), theme.frame_color(isActiveWindow()));
    }

    void mousePressEvent(QMouseEvent* event) override
    {
        if (event->button() == Qt::LeftButton)
        {
            window_chrome::start_system_drag(window()->windowHandle(), *event, edges_);
        }
    }

   private:
    Qt::Edges edges_;
};

void window_chrome::start_system_drag(QWindow* handle, const QMouseEvent& event, Qt::Edges edges)
{
    if (!handle || !event.buttons().testFlag(Qt::LeftButton))
    {
        return;
    }
    const bool started = edges ? handle->startSystemResize(edges) : handle->startSystemMove();
    if (!started || QGuiApplication::platformName() != "xcb" || !QGuiApplication::mouseButtons().testFlag(Qt::LeftButton))
    {
        return;
    }

    // X11 窗口管理器接管拖动后会收走松键事件。结束 Qt 的隐式鼠标抓取，
    // 让光标随指针下的控件更新，系统拖动仍由窗口管理器处理。
    QMouseEvent release(QEvent::MouseButtonRelease,
                        event.scenePosition(),
                        event.scenePosition(),
                        event.globalPosition(),
                        Qt::LeftButton,
                        event.buttons() & ~Qt::LeftButton,
                        event.modifiers(),
                        event.pointingDevice());
    release.setTimestamp(event.timestamp());
    QCoreApplication::sendEvent(handle, &release);
}

void window_chrome::install(QMainWindow* window)
{
    auto* bar = new title_bar(window, title_bar_buttons::all);
    window->setMenuWidget(bar);
    new window_chrome(window, bar);
}

void window_chrome::install(QDialog* dialog)
{
    auto* bar = new title_bar(dialog, title_bar_buttons::close_only);
    dialog->layout()->setMenuBar(bar);
    dialog->setSizeGripEnabled(false);    // 边框本身可以拖动缩放
    new window_chrome(dialog, bar);
}

window_chrome::window_chrome(QWidget* window, title_bar* bar) : QObject(window), window_(window), title_bar_(bar)
{
    window->setWindowFlag(Qt::FramelessWindowHint);
    for (const Qt::Edges edges : {Qt::Edges(Qt::LeftEdge),
                                  Qt::Edges(Qt::RightEdge),
                                  Qt::Edges(Qt::TopEdge),
                                  Qt::Edges(Qt::BottomEdge),
                                  Qt::LeftEdge | Qt::TopEdge,
                                  Qt::RightEdge | Qt::TopEdge,
                                  Qt::LeftEdge | Qt::BottomEdge,
                                  Qt::RightEdge | Qt::BottomEdge})
    {
        edges_.append(new window_edge(window, edges));
    }
    window->installEventFilter(this);
    refresh();
}

bool window_chrome::eventFilter(QObject* watched, QEvent* event)
{
    switch (event->type())
    {
        case QEvent::Resize:
            place_edges();
            break;
        case QEvent::Show:
        case QEvent::StyleChange:
        case QEvent::WindowStateChange:
        case QEvent::WindowTitleChange:
        case QEvent::WindowIconChange:
        case QEvent::ActivationChange:
            refresh();
            break;
        default:
            break;
    }
    return QObject::eventFilter(watched, event);
}

void window_chrome::refresh()
{
    const bool framed = !window_->isMaximized() && !window_->isFullScreen();
    const int margin = framed ? current_theme().frame.width : 0;
    window_->setContentsMargins(margin, margin, margin, margin);
    if (qobject_cast<QDialog*>(window_) != nullptr && window_->layout()->menuBar() != title_bar_)
    {
        window_->layout()->setMenuBar(title_bar_);    // QMessageBox 会在显示前重建布局
    }
    title_bar_->setVisible(!window_->isFullScreen());
    title_bar_->refresh();
    for (window_edge* edge : std::as_const(edges_))
    {
        edge->setVisible(framed);
        edge->update();
    }
    place_edges();
}

void window_chrome::place_edges()
{
    for (window_edge* edge : std::as_const(edges_))
    {
        edge->place(window_->size());
    }
}
