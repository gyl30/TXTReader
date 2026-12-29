#ifndef TXTREADER_READING_SIDEBAR_H
#define TXTREADER_READING_SIDEBAR_H

#include <functional>

#include <QString>
#include <QWidget>

class QAbstractItemView;
class QListView;
class QStackedWidget;
class QTabBar;
class lazy_list_model;

struct sidebar_entry
{
    QString text;
    QString tool_tip;
};

// 正文左侧的目录、书签和搜索结果，三页共用同一块位置。
class reading_sidebar : public QWidget
{
    Q_OBJECT

   public:
    enum class page
    {
        chapters,
        bookmarks,
        search_results,
    };

    // 条目很多，显示到时才生成内容。
    using entry_source = std::function<sidebar_entry(int row)>;

    explicit reading_sidebar(QWidget* parent = nullptr);

    void show_page(page target);
    [[nodiscard]] page current_page() const;

    void set_chapters(int count, const entry_source& source);
    void set_current_chapter(int index);
    void set_bookmarks(int count, const entry_source& source);
    void set_search_results(int count, const entry_source& source);
    void extend_search_results(int count);
    void set_current_search_result(int index);

   signals:
    void chapter_selected(int index);
    void bookmark_selected(int index);
    void bookmark_removal_requested(int index);
    void search_result_selected(int index);

   private:
    void remove_current_bookmark();

    QTabBar* tabs_;
    QStackedWidget* pages_;
    lazy_list_model* chapter_model_;
    QListView* chapter_list_;
    lazy_list_model* bookmark_model_;
    QListView* bookmark_list_;
    lazy_list_model* search_model_;
    QAbstractItemView* search_list_;
};

#endif    // TXTREADER_READING_SIDEBAR_H
