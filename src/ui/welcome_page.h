#ifndef TXTREADER_WELCOME_PAGE_H
#define TXTREADER_WELCOME_PAGE_H

#include <QVariantList>
#include <QVariantMap>
#include <QWidget>

class QLabel;
class QListWidget;

// 没有打开文件时显示的页面。
class welcome_page : public QWidget
{
    Q_OBJECT

   public:
    explicit welcome_page(QWidget* parent = nullptr);

    void set_recent_files(const QVariantList& recent_files);

   signals:
    void open_requested();
    void recent_file_requested(const QVariantMap& file_info);

   private:
    QLabel* recent_title_;
    QListWidget* recent_list_;
};

#endif    // TXTREADER_WELCOME_PAGE_H
