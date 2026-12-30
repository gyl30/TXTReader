#include "reader_toolbar.h"

#include <utility>

#include <QFontDatabase>
#include <QLabel>
#include <QLayout>
#include <QLineEdit>
#include <QRawFont>
#include <QResizeEvent>
#include <QTimer>

#include "plain_text.h"
#include "theme_icons.h"

// 计数占用原来的弹性留白，位数变化不参与工具栏宽度计算。
class search_count final : public QLabel
{
   public:
    QSize sizeHint() const override { return {fontMetrics().horizontalAdvance("99/99") + 2 * margin(), fontMetrics().height()}; }
    QSize minimumSizeHint() const override { return sizeHint(); }

   protected:
    void paintEvent(QPaintEvent* event) override
    {
        if (QLabel::sizeHint().width() <= width())
        {
            QLabel::paintEvent(event);
        }
    }
};

reader_toolbar::reader_toolbar() : QToolBar("主工具栏")
{
    setMovable(false);
    setIconSize(QSize(24, 18));
    setToolButtonStyle(Qt::ToolButtonTextOnly);
}

void reader_toolbar::add_command(QAction* action, const QString& icon, const QString& checked_icon)
{
    addAction(action);
    commands_.append({action, icon, checked_icon});
}

QAction* reader_toolbar::add_command(const QString& text, const QString& icon)
{
    auto* action = new QAction(text, this);
    add_command(action, icon);
    return action;
}

void reader_toolbar::add_search_field(QLineEdit* field)
{
    field_ = field;
    count_ = new search_count();
    count_->setObjectName("toolbarSearchCount");
    count_->setAlignment(Qt::AlignRight | Qt::AlignVCenter);
    count_->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Preferred);
    count_->setMargin(4);
    addWidget(count_);
    field->setFixedWidth(150);
    field->setSizePolicy(QSizePolicy::Fixed, QSizePolicy::Preferred);
    addWidget(field);
    connect(field, &QLineEdit::textChanged, field, [field](const QString& text)
    {
        field->setToolTip(text.isEmpty() ? QStringLiteral("搜索全文（/）") : plain_tool_tip(text));
    });
}

void reader_toolbar::set_search_position(int current, int total)
{
    count_->setText(current > 0 ? QString("%1/%2").arg(current).arg(total) : QString());
}

void reader_toolbar::update_icons()
{
    const QColor color = palette().color(QPalette::ButtonText);
    // 只显示文字时图标不可见，换色推迟到 fit_commands 切回图标时进行。首次仍须加载，测量图标布局时要用。
    const bool hidden = toolButtonStyle() == Qt::ToolButtonTextOnly && icon_color_.isValid();
    if (hidden || icon_color_ == color)
    {
        return;
    }
    icon_color_ = color;
    for (const auto& item : std::as_const(commands_))
    {
        item.action->setIcon(load_toolbar_icon(item.icon, item.checked_icon, color));
    }
}

static QFont search_font(QFont font)
{
    // 使用系统为中文选取的字体，让提示和输入的文字共用同一套字体度量。
    const auto chinese = QRawFont::fromFont(font, QFontDatabase::SimplifiedChinese);
    if (chinese.isValid() && chinese.supportsCharacter(u'搜'))
    {
        font.setFamily(chinese.familyName());
    }
    return font;
}

static void align_search_text(QLineEdit* field)
{
    // 以基线为原点，让字形中心与行框中心重合。上下边距相抵，不改变工具栏高度。
    const auto metrics = field->fontMetrics();
    const QRectF ink = metrics.tightBoundingRect(field->placeholderText());
    const qreal line_center = (metrics.descent() - metrics.ascent()) / 2.0;
    const int offset = qRound(ink.center().y() - line_center);
    field->setTextMargins(0, -offset, 0, offset);
}

void reader_toolbar::update_metrics()
{
    ensurePolished();
    update_icons();
    if (measured_dpi_ == logicalDpiY() && measured_font_ == font())
    {
        // Qt 更换样式表时可能把输入框恢复为继承的字体。
        if (field_->font() != search_font_)
        {
            field_->setFont(search_font_);
        }
        return;
    }
    measured_dpi_ = logicalDpiY();
    measured_font_ = font();
    search_font_ = search_font(measured_font_);
    field_->setFont(search_font_);
    align_search_text(field_);
    setToolButtonStyle(Qt::ToolButtonTextOnly);
    layout()->invalidate();
    const QSize text = QToolBar::sizeHint();
    text_width_ = text.width();
    setToolButtonStyle(Qt::ToolButtonIconOnly);
    layout()->invalidate();
    const QSize icons = QToolBar::sizeHint();
    compact_size_ = QSize(icons.width(), qMax(text.height(), icons.height()));
    fit_commands(width());
    updateGeometry();
}

void reader_toolbar::fit_commands(int available_width)
{
    setToolButtonStyle(available_width >= text_width_ ? Qt::ToolButtonTextOnly : Qt::ToolButtonIconOnly);
    update_icons();
}

void reader_toolbar::resizeEvent(QResizeEvent* event)
{
    fit_commands(event->size().width());
    QToolBar::resizeEvent(event);
}

bool reader_toolbar::event(QEvent* event)
{
    const bool handled = QToolBar::event(event);
    if (text_width_ > 0 && event->type() == QEvent::PaletteChange)
    {
        update_icons();
    }
    if (text_width_ > 0 && (event->type() == QEvent::FontChange || event->type() == QEvent::ScreenChangeInternal))
    {
        QTimer::singleShot(0, this, &reader_toolbar::update_metrics);
    }
    return handled;
}
