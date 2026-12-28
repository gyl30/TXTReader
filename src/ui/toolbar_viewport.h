#pragma once

#include <QScrollArea>
#include <QScrollBar>
#include <QToolBar>

// 原生工具栏会把放不下的控件收到扩展菜单中，搜索框也会失去焦点。
// 让工具栏保持完整宽度，只在窗口过窄时滚动外层视口。
class toolbar_viewport final : public QScrollArea
{
   public:
    toolbar_viewport(QToolBar* bar, QWidget* field) : bar_(bar), field_(field)
    {
        setFrameShape(QFrame::NoFrame);
        setWidgetResizable(true);
        setVerticalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        setWidget(bar);
        viewport()->setAutoFillBackground(false);
        bar_->setAutoFillBackground(false);
        setFocusPolicy(Qt::NoFocus);
        update_metrics();
    }

    void update_metrics()
    {
        bar_->ensurePolished();
        const QSize size = bar_->sizeHint();
        // 优先压缩搜索框，保留所有文字命令。
        const int field_width = qMin(field_->sizeHint().width(), field_->maximumWidth());
        bar_->setMinimumWidth(size.width() - qMax(0, field_width - field_->minimumWidth()));
        const int extra = width() < bar_->minimumWidth() ? horizontalScrollBar()->sizeHint().height() : 0;
        setFixedHeight(size.height() + extra);
    }

   protected:
    void resizeEvent(QResizeEvent* event) override
    {
        QScrollArea::resizeEvent(event);
        update_metrics();
    }

   private:
    QToolBar* bar_;
    QWidget* field_;
};
