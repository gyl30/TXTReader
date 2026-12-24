#include "app_theme.h"

#include <algorithm>

const QList<app_theme>& app_themes()
{
    static const QList<app_theme> themes = {
        {"light",
         "亮色",
         QColor("#F6F4EF"),
         QColor("#FFFFFF"),
         QColor("#2B2622"),
         QColor("#5A5148"),
         QColor("#7A5230"),
         QColor("#FFFFFF"),
         "cream"},
        {"dark",
         "暗色",
         QColor("#262626"),
         QColor("#313131"),
         QColor("#C8C4BC"),
         QColor("#A09A90"),
         QColor("#D9A86C"),
         QColor("#1E1E1E"),
         "charcoal"},
        {"xp",
         "Windows XP",
         QColor("#ECE9D8"),
         QColor("#FFFFFF"),
         QColor("#222222"),
         QColor("#5F5C4D"),
         QColor("#316AC5"),
         QColor("#FFFFFF"),
         "ivory",
         ":/themes/xp.qss",
         {QColor("#0A4FC4"), QColor("#7A96DF"), 3},
         {34, {28, 26}, 2, 4, 2, 10, window_button_style::symbols, true},
         "xp"},
        {"macos",
         "Mac OS X",
         QColor("#EDEDED"),
         QColor("#FFFFFF"),
         QColor("#1E1E1E"),
         QColor("#4A4A4A"),
         QColor("#2F6CC0"),
         QColor("#FFFFFF"),
         "cloud",
         ":/themes/macos.qss",
         {QColor("#7D7D7D"), QColor("#B0B0B0"), 1},
         {30, {20, 22}, 1, 9, 1, 6, window_button_style::lights},
         "macos"},
    };
    return themes;
}

const app_theme& find_app_theme(const QString& id)
{
    const auto& themes = app_themes();
    const auto it = std::find_if(themes.begin(), themes.end(), [&id](const app_theme& theme) { return theme.id == id; });
    return it == themes.end() ? themes.first() : *it;
}

QColor app_theme::frame_color(bool active) const
{
    if (frame.active.isValid())
    {
        return active ? frame.active : frame.inactive;
    }
    QColor color = text;
    color.setAlphaF(active ? 0.45F : 0.25F);
    return color;
}

QPalette app_theme::palette() const
{
    QPalette palette(base, window);
    for (const auto role : {QPalette::WindowText, QPalette::Text, QPalette::ButtonText, QPalette::ToolTipText})
    {
        palette.setColor(role, text);
        palette.setColor(QPalette::Disabled, role, muted_text);
    }
    palette.setColor(QPalette::Base, base);
    palette.setColor(QPalette::AlternateBase, window);
    palette.setColor(QPalette::ToolTipBase, base);
    palette.setColor(QPalette::PlaceholderText, muted_text);
    palette.setColor(QPalette::Highlight, accent);
    palette.setColor(QPalette::HighlightedText, accent_text);
    return palette;
}
