#ifndef TXTREADER_WINDOW_CHROME_H
#define TXTREADER_WINDOW_CHROME_H

#include <QList>
#include <QObject>

class QDialog;
class QMainWindow;
class QMouseEvent;
class QWindow;
class title_bar;
class window_edge;

// 用自绘的标题栏和边框替换系统窗口装饰，随窗口一起销毁。
class window_chrome : public QObject
{
    Q_OBJECT

   public:
    static void install(QMainWindow* window);
    // 对话框必须已经建好布局
    static void install(QDialog* dialog);

    // 指定边缘时缩放窗口，否则由标题栏拖动窗口。
    static void start_system_drag(QWindow* handle, const QMouseEvent& event, Qt::Edges edges = {});

   protected:
    bool eventFilter(QObject* watched, QEvent* event) override;

   private:
    window_chrome(QWidget* window, title_bar* bar);
    void refresh();
    void place_edges();

    QWidget* window_;
    title_bar* title_bar_;
    QList<window_edge*> edges_;
};

#endif    // TXTREADER_WINDOW_CHROME_H
