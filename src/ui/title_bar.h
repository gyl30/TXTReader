#ifndef TXTREADER_TITLE_BAR_H
#define TXTREADER_TITLE_BAR_H

#include <QList>
#include <QPoint>
#include <QWidget>

class QLabel;
class QToolButton;
class window_button;

enum class title_bar_buttons
{
    close_only,
    all,
};

// 自绘标题栏：拖动移动窗口，双击最大化或还原。
class title_bar : public QWidget
{
    Q_OBJECT

   public:
    title_bar(QWidget* window, title_bar_buttons buttons);

    // 主题、标题、激活状态或最大化状态变化后调用
    void refresh();

   protected:
    void mousePressEvent(QMouseEvent* event) override;
    void mouseMoveEvent(QMouseEvent* event) override;
    void mouseDoubleClickEvent(QMouseEvent* event) override;

   private:
    void toggle_maximized();

    QLabel* title_;
    QList<window_button*> buttons_;
    window_button* maximize_ = nullptr;
    QPoint press_position_;
    bool pressed_ = false;
};

#endif    // TXTREADER_TITLE_BAR_H
