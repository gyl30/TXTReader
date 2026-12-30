#ifndef TXTREADER_READING_STATUS_BAR_H
#define TXTREADER_READING_STATUS_BAR_H

#include <QStatusBar>
#include <QString>

class QLabel;
class QTimer;

// 左侧显示当前章节，右侧显示搜索结果序号和阅读进度。间距和分隔线由主题样式决定。
class reading_status_bar : public QStatusBar
{
    Q_OBJECT

   public:
    explicit reading_status_bar(QWidget* parent = nullptr);

    void set_chapter(const QString& text);
    void set_progress(const QString& text);
    // total 为 0 时隐藏
    void set_search_position(int current, int total);

    // 暂时盖住章节名。timeout 为 0 时一直显示，直到下一条消息或 clear_notice。
    enum class notice { none, general, search };
    void show_notice(const QString& text, int timeout, notice kind = notice::general);
    void clear_search_notice();
    void clear_notice();

   signals:
    void search_feedback_changed(const QString& text);

   private:
    QLabel* chapter_label_;
    QLabel* search_label_;
    QLabel* progress_label_;
    QTimer* notice_timer_;
    QString chapter_;
    notice notice_ = notice::none;
};

#endif    // TXTREADER_READING_STATUS_BAR_H
