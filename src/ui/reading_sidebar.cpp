#include "reading_sidebar.h"

#include <utility>

#include <QAbstractListModel>
#include <QAction>
#include <QListView>
#include <QPainter>
#include <QSignalBlocker>
#include <QStackedWidget>
#include <QTabBar>
#include <QVBoxLayout>

#include "plain_text.h"

static constexpr int kMinimumWidth = 160;

class lazy_list_model : public QAbstractListModel
{
   public:
    using QAbstractListModel::QAbstractListModel;

    void reset(int count, reading_sidebar::entry_source source)
    {
        beginResetModel();
        count_ = count;
        source_ = std::move(source);
        endResetModel();
    }

    void extend(int count)
    {
        beginInsertRows({}, count_, count - 1);
        count_ = count;
        endInsertRows();
    }

    [[nodiscard]] int rowCount(const QModelIndex& parent = {}) const override { return parent.isValid() ? 0 : count_; }

    [[nodiscard]] QVariant data(const QModelIndex& index, int role) const override
    {
        if (!index.isValid() || (role != Qt::DisplayRole && role != Qt::ToolTipRole))
        {
            return {};
        }
        const sidebar_entry entry = source_(index.row());
        return role == Qt::DisplayRole ? entry.text : plain_tool_tip(entry.tool_tip);
    }

   private:
    int count_ = 0;
    reading_sidebar::entry_source source_;
};

// 没有条目时显示一句提示。
class hinted_list_view : public QListView
{
   public:
    explicit hinted_list_view(const QString& hint) : hint_(hint)
    {
        setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        setUniformItemSizes(true);
        setEditTriggers(QAbstractItemView::NoEditTriggers);
    }

   protected:
    void paintEvent(QPaintEvent* event) override
    {
        QListView::paintEvent(event);
        if (model()->rowCount() == 0)
        {
            QPainter painter(viewport());
            painter.setPen(palette().color(QPalette::PlaceholderText));
            painter.drawText(viewport()->rect().adjusted(12, 16, -12, 0), Qt::AlignTop | Qt::AlignHCenter | Qt::TextWordWrap, hint_);
        }
    }

   private:
    QString hint_;
};

reading_sidebar::reading_sidebar(QWidget* parent)
    : QWidget(parent),
      tabs_(new QTabBar()),
      pages_(new QStackedWidget()),
      chapter_model_(new lazy_list_model(this)),
      chapter_list_(new QListView()),
      bookmark_model_(new lazy_list_model(this)),
      bookmark_list_(new hinted_list_view("还没有书签\n在正文上点右键添加，或按 M")),
      search_model_(new lazy_list_model(this)),
      search_list_(new hinted_list_view("没有搜索结果\n按 / 搜索全文"))
{
    setObjectName("readingSidebar");
    setAttribute(Qt::WA_StyledBackground);
    setMinimumWidth(kMinimumWidth);

    chapter_list_->setObjectName("chapterList");
    chapter_list_->setModel(chapter_model_);
    chapter_list_->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    chapter_list_->setUniformItemSizes(true);
    bookmark_list_->setObjectName("bookmarkList");
    bookmark_list_->setModel(bookmark_model_);
    search_list_->setObjectName("searchResultList");
    search_list_->setModel(search_model_);

    tabs_->setObjectName("sidebarTabs");
    tabs_->hide();
    tabs_->setDrawBase(false);
    tabs_->setExpanding(true);
    tabs_->setFocusPolicy(Qt::NoFocus);
    const std::pair<QString, QWidget*> pages[] = {{"目录", chapter_list_}, {"书签", bookmark_list_}, {"搜索", search_list_}};
    for (const auto& [title, widget] : pages)
    {
        tabs_->addTab(title);
        pages_->addWidget(widget);
    }

    auto* column = new QVBoxLayout(this);
    column->setContentsMargins(0, 0, 0, 0);
    column->setSpacing(0);
    column->addWidget(tabs_);
    column->addWidget(pages_, 1);

    auto* remove_bookmark = new QAction("删除书签", bookmark_list_);
    remove_bookmark->setShortcut(QKeySequence::Delete);
    remove_bookmark->setShortcutContext(Qt::WidgetShortcut);
    bookmark_list_->addAction(remove_bookmark);
    bookmark_list_->setContextMenuPolicy(Qt::ActionsContextMenu);

    connect(tabs_, &QTabBar::currentChanged, this, [this](int index)
    {
        pages_->setCurrentIndex(index);
        // 普通阅读时目录直接顶到工具栏，查看书签或搜索结果时才需要切页。
        tabs_->setVisible(current_page() != page::chapters || search_model_->rowCount() > 0);
    });
    connect(chapter_list_, &QListView::clicked, this, [this](const QModelIndex& index) { emit chapter_selected(index.row()); });
    connect(bookmark_list_, &QListView::clicked, this, [this](const QModelIndex& index) { emit bookmark_selected(index.row()); });
    connect(search_list_, &QListView::clicked, this, [this](const QModelIndex& index) { emit search_result_selected(index.row()); });
    connect(remove_bookmark, &QAction::triggered, this, &reading_sidebar::remove_current_bookmark);
}

void reading_sidebar::show_page(page target) { tabs_->setCurrentIndex(static_cast<int>(target)); }

reading_sidebar::page reading_sidebar::current_page() const { return static_cast<page>(tabs_->currentIndex()); }

void reading_sidebar::set_chapters(int count, const entry_source& source) { chapter_model_->reset(count, source); }

void reading_sidebar::set_current_chapter(int index)
{
    const QModelIndex current = chapter_model_->index(index);
    chapter_list_->setCurrentIndex(current);
    if (current.isValid())
    {
        chapter_list_->scrollTo(current, QAbstractItemView::PositionAtCenter);
    }
}

void reading_sidebar::set_bookmarks(int count, const entry_source& source) { bookmark_model_->reset(count, source); }

void reading_sidebar::set_search_results(int count, const entry_source& source)
{
    search_model_->reset(count, source);
    tabs_->setVisible(current_page() != page::chapters || count > 0);
}

void reading_sidebar::extend_search_results(int count) { search_model_->extend(count); }

void reading_sidebar::set_current_search_result(int index)
{
    const QModelIndex current = search_model_->index(index);
    if (search_list_->currentIndex() != current)
    {
        search_list_->setCurrentIndex(current);
        search_list_->scrollTo(current, QAbstractItemView::PositionAtCenter);
    }
}

void reading_sidebar::remove_current_bookmark()
{
    const QModelIndex current = bookmark_list_->currentIndex();
    if (current.isValid())
    {
        emit bookmark_removal_requested(current.row());
    }
}
