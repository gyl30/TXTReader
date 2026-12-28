#pragma once

#include <QToolBar>

class QLineEdit;

// 所有命令共用一种显示方式，搜索框在两种布局中都可直接使用。
class reader_toolbar final : public QToolBar
{
   public:
    reader_toolbar();
    void add_command(QAction* action, const QString& icon, const QString& checked_icon = {});
    QAction* add_command(const QString& text, const QString& icon);
    void add_search_field(QLineEdit* field);
    void update_metrics();
    [[nodiscard]] QSize minimumSizeHint() const override { return compact_size_; }

   protected:
    void resizeEvent(QResizeEvent* event) override;
    void changeEvent(QEvent* event) override;

   private:
    struct command
    {
        QAction* action;
        QString icon;
        QString checked_icon;
    };

    void update_icons();
    void fit_commands(int available_width);

    QList<command> commands_;
    QLineEdit* field_ = nullptr;
    QColor icon_color_;
    QSize compact_size_;
    int text_width_ = 0;
};
