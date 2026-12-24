#include "reading_theme.h"

#include <algorithm>

static reading_theme light_theme(const QString& id, const QString& name, const QColor& background)
{
    return {id, name, background, QColor("#2B2622"), QColor("#5A5148"), QColor("#7A5230"), QColor("#FFFFFF")};
}

const QList<reading_theme>& reading_themes()
{
    static const QList<reading_theme> themes = {
        light_theme("cream", "米黄", QColor("#FDF6E3")),
        light_theme("green", "豆绿", QColor("#C7EDCC")),
        light_theme("blue", "天蓝", QColor("#D6EAF8")),
        light_theme("lilac", "淡紫", QColor("#F5EEF8")),
        light_theme("apricot", "杏色", QColor("#FAE5D3")),
        light_theme("gray", "浅灰", QColor("#E5E7E9")),
        {"night", "夜间", QColor("#1E1E1E"), QColor("#C8C4BC"), QColor("#A09A90"), QColor("#D9A86C"), QColor("#1E1E1E")},
        {"ink", "墨蓝", QColor("#1B2430"), QColor("#C3CBD6"), QColor("#98A3B3"), QColor("#8FB4DC"), QColor("#1B2430")},
        {"xp",
         "Windows XP",
         QColor("#FAF8EF"),
         QColor("#222222"),
         QColor("#6B6858"),
         QColor("#316AC5"),
         QColor("#FFFFFF"),
         QColor("#ECE9D8"),
         ":/themes/xp.qss",
         {QColor("#0A4FC4"), QColor("#7A96DF"), 3},
         {34, {28, 26}, 2, 4, 2},
         QColor("#1C4BA0")},
    };
    return themes;
}

const reading_theme& find_reading_theme(const QString& id)
{
    const auto& themes = reading_themes();
    const auto it = std::find_if(themes.begin(), themes.end(), [&id](const reading_theme& theme) { return theme.id == id; });
    return it == themes.end() ? themes.first() : *it;
}

QColor reading_theme::frame_color(bool active) const
{
    if (frame.active.isValid())
    {
        return active ? frame.active : frame.inactive;
    }
    QColor color = text;
    color.setAlphaF(active ? 0.45F : 0.25F);
    return color;
}

QPalette reading_theme::palette() const
{
    const bool dark = background.lightnessF() < 0.5;
    const QColor raised = dark ? background.lighter(140) : background.lighter(103);

    QPalette palette(window == background ? raised : window, window);
    for (const auto role : {QPalette::WindowText, QPalette::Text, QPalette::ButtonText, QPalette::ToolTipText})
    {
        palette.setColor(role, text);
        palette.setColor(QPalette::Disabled, role, muted_text);
    }
    palette.setColor(QPalette::Base, raised);
    palette.setColor(QPalette::AlternateBase, background);
    palette.setColor(QPalette::ToolTipBase, raised);
    palette.setColor(QPalette::PlaceholderText, muted_text);
    palette.setColor(QPalette::Highlight, accent);
    palette.setColor(QPalette::HighlightedText, accent_text);
    return palette;
}
