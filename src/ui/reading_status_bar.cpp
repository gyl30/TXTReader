#include "reading_status_bar.h"

#include <QLabel>
#include <QTimer>

static QLabel* create_label(const QString& object_name)
{
    auto* label = new QLabel();
    label->setObjectName(object_name);
    label->setTextFormat(Qt::PlainText);
    return label;
}

reading_status_bar::reading_status_bar(QWidget* parent)
    : QStatusBar(parent),
      chapter_label_(create_label("statusChapter")),
      search_label_(create_label("statusSearch")),
      progress_label_(create_label("statusProgress")),
      notice_timer_(new QTimer(this))
{
    setSizeGripEnabled(false);
    chapter_label_->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);    // 过长的章节名不能撑宽窗口
    addWidget(chapter_label_, 1);
    addPermanentWidget(search_label_);
    addPermanentWidget(progress_label_);
    set_search_position(0, 0);
    set_progress("");

    notice_timer_->setSingleShot(true);
    connect(notice_timer_, &QTimer::timeout, this, &reading_status_bar::clear_notice);
}

void reading_status_bar::set_chapter(const QString& text)
{
    chapter_ = text;
    if (notice_ == notice::none)
    {
        chapter_label_->setText(chapter_);
    }
}

void reading_status_bar::set_progress(const QString& text)
{
    progress_label_->setText(text);
    progress_label_->setVisible(!text.isEmpty());
}

void reading_status_bar::set_search_position(int current, int total)
{
    search_label_->setText(QString("%1 / %2").arg(current).arg(total));
    search_label_->setVisible(total > 0);
}

void reading_status_bar::show_notice(const QString& text, int timeout, notice kind)
{
    if (kind == notice::search || notice_ == notice::search)
    {
        emit search_feedback_changed(kind == notice::search && timeout > 0 ? text : QString());
    }
    notice_ = kind;
    chapter_label_->setText(text);
    notice_timer_->stop();
    if (timeout > 0)
    {
        notice_timer_->start(timeout);
    }
}

void reading_status_bar::clear_search_notice()
{
    if (notice_ == notice::search)
    {
        clear_notice();
    }
}

void reading_status_bar::clear_notice()
{
    notice_timer_->stop();
    if (notice_ == notice::search)
    {
        emit search_feedback_changed({});
    }
    notice_ = notice::none;
    chapter_label_->setText(chapter_);
}
