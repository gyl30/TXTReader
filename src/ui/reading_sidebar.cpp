#include "reading_sidebar.h"

#include <algorithm>

#include <QAbstractItemDelegate>
#include <QAbstractListModel>
#include <QAction>
#include <QListView>
#include <QPainter>
#include <QPaintEvent>
#include <QScrollBar>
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

static void draw_hint(QWidget* viewport, const QString& hint)
{
    QPainter painter(viewport);
    painter.setPen(viewport->palette().color(QPalette::PlaceholderText));
    painter.drawText(viewport->rect().adjusted(12, 16, -12, 0), Qt::AlignTop | Qt::AlignHCenter | Qt::TextWordWrap, hint);
}

class search_result_view : public QAbstractItemView
{
   public:
    search_result_view()
    {
        setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        setEditTriggers(NoEditTriggers);
        setSelectionMode(SingleSelection);
        setVerticalScrollMode(ScrollPerItem);
        verticalScrollBar()->setSingleStep(1);
    }

    QModelIndex indexAt(const QPoint& point) const override
    {
        return viewport()->rect().contains(point) ? model()->index(first_row() + point.y() / row_height_, 0) : QModelIndex{};
    }

    QRect visualRect(const QModelIndex& index) const override
    {
        if (!index.isValid())
        {
            return {};
        }
        return {0, row_y(index.row() - first_row()), viewport()->width(), row_height_};
    }

    void scrollTo(const QModelIndex& index, ScrollHint hint) override
    {
        if (!index.isValid())
        {
            return;
        }
        executeDelayedItemsLayout();
        const int row = index.row();
        const int page = verticalScrollBar()->pageStep();
        int top = row;
        if (hint == PositionAtCenter)
        {
            top -= page / 2;
        }
        else if (hint == PositionAtBottom || (hint == EnsureVisible && row >= first_row() + page))
        {
            top -= page - 1;
        }
        else if (hint == EnsureVisible && row >= first_row())
        {
            return;
        }
        verticalScrollBar()->setValue(top);
    }

   protected:
    void rowsInserted(const QModelIndex& parent, int start, int end) override
    {
        QAbstractItemView::rowsInserted(parent, start, end);
        updateGeometries();
        viewport()->update();
    }

    void updateGeometries() override
    {
        QAbstractItemView::updateGeometries();
        const int count = model()->rowCount();
        row_height_ = count ? qMax(1, sizeHintForIndex(model()->index(0, 0)).height()) : 1;
        const int page = qMax(1, viewport()->height() / row_height_);
        verticalScrollBar()->setPageStep(page);
        verticalScrollBar()->setRange(0, qMax(0, count - page));
    }

    void paintEvent(QPaintEvent* event) override
    {
        if (model()->rowCount() == 0)
        {
            draw_hint(viewport(), "没有搜索结果\n按 / 搜索全文");
            return;
        }
        const auto hover = viewport()->underMouse() ? indexAt(viewport()->mapFromGlobal(QCursor::pos())) : QModelIndex{};
        QPainter painter(viewport());
        QStyleOptionViewItem option;
        initViewItemOption(&option);
        const int end = qMin(model()->rowCount(), first_row() + event->rect().bottom() / row_height_ + 1);
        for (int row = first_row() + event->rect().top() / row_height_; row < end; ++row)
        {
            const auto index = model()->index(row, 0);
            option.rect = visualRect(index);
            option.state.setFlag(QStyle::State_Selected, selectionModel()->isSelected(index));
            option.state.setFlag(QStyle::State_HasFocus, hasFocus() && currentIndex() == index);
            option.state.setFlag(QStyle::State_MouseOver, hover == index);
            itemDelegateForIndex(index)->paint(&painter, option, index);
        }
    }

    QModelIndex moveCursor(CursorAction action, Qt::KeyboardModifiers) override
    {
        int row = currentIndex().row();
        switch (action)
        {
            case MoveHome:
                row = 0;
                break;
            case MoveEnd:
                row = model()->rowCount() - 1;
                break;
            case MoveUp:
            case MovePrevious:
                --row;
                break;
            case MoveDown:
            case MoveNext:
                ++row;
                break;
            case MovePageUp:
                row -= verticalScrollBar()->pageStep();
                break;
            case MovePageDown:
                row += verticalScrollBar()->pageStep();
                break;
            default:
                return currentIndex();
        }
        return model()->index(std::clamp(row, 0, qMax(0, model()->rowCount() - 1)), 0);
    }

    int horizontalOffset() const override { return 0; }
    int verticalOffset() const override { return row_y(first_row()); }
    bool isIndexHidden(const QModelIndex&) const override { return false; }

    void setSelection(const QRect& rect, QItemSelectionModel::SelectionFlags command) override
    {
        selectionModel()->select(indexAt(rect.center()), command);
    }

    QRegion visualRegionForSelection(const QItemSelection& selection) const override
    {
        QRegion region;
        for (const auto& range : selection)
        {
            region += visualRect(range.topLeft());
        }
        return region;
    }

   private:
    int first_row() const { return verticalScrollBar()->value(); }

    int row_y(int row) const
    {
        constexpr qint64 limit = 1 << 30;
        return static_cast<int>(std::clamp(qint64(row) * row_height_, -limit, limit));
    }

    int row_height_ = 1;
};

class bookmark_list_view : public QListView
{
   public:
    bookmark_list_view()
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
            draw_hint(viewport(), "还没有书签\n在正文上点右键添加，或按 M");
        }
    }
};

reading_sidebar::reading_sidebar(QWidget* parent)
    : QWidget(parent),
      tabs_(new QTabBar()),
      pages_(new QStackedWidget()),
      chapter_model_(new lazy_list_model(this)),
      chapter_list_(new QListView()),
      bookmark_model_(new lazy_list_model(this)),
      bookmark_list_(new bookmark_list_view()),
      search_model_(new lazy_list_model(this)),
      search_list_(new search_result_view())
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
    connect(search_list_, &QAbstractItemView::clicked, this, [this](const QModelIndex& index) { emit search_result_selected(index.row()); });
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
