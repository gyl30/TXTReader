#include "reading_background.h"

#include <algorithm>

static reading_background light_background(const QString& id, const QString& name, const QColor& color)
{
    const QColor text("#2B2622");
    return {id, name, color, text, text, QColor("#7A5230"), QColor("#FFFFFF")};
}

static reading_background dark_background(
    const QString& id, const QString& name, const QColor& color, const QColor& text, const QColor& highlight)
{
    return {id, name, color, text, text, highlight, color};
}

const QList<reading_background>& reading_backgrounds()
{
    static const QList<reading_background> backgrounds = {
        light_background("cream", "米黄", QColor("#FDF6E3")),
        light_background("green", "豆绿", QColor("#C7EDCC")),
        light_background("blue", "天蓝", QColor("#D6EAF8")),
        light_background("lilac", "淡紫", QColor("#F5EEF8")),
        light_background("apricot", "杏色", QColor("#FAE5D3")),
        light_background("gray", "浅灰", QColor("#E5E7E9")),
        {"ivory", "米白", QColor("#FAF8EF"), QColor("#222222"), QColor("#1C4BA0"), QColor("#316AC5"), QColor("#FFFFFF")},
        {"cloud", "云白", QColor("#F8F9FB"), QColor("#1E1E1E"), QColor("#1E1E1E"), QColor("#2F6CC0"), QColor("#FFFFFF")},
        dark_background("charcoal", "炭黑", QColor("#1E1E1E"), QColor("#C8C4BC"), QColor("#D9A86C")),
        dark_background("ink", "墨蓝", QColor("#1B2430"), QColor("#C3CBD6"), QColor("#8FB4DC")),
    };
    return backgrounds;
}

const reading_background& find_reading_background(const QString& id)
{
    const auto& backgrounds = reading_backgrounds();
    const auto it =
        std::find_if(backgrounds.begin(), backgrounds.end(), [&id](const reading_background& background) { return background.id == id; });
    return it == backgrounds.end() ? backgrounds.first() : *it;
}

bool reading_background::is_dark() const { return color.lightnessF() < 0.5; }

const QList<QColor>& dynamic_background_colors(bool dark)
{
    static const QList<QColor> light_colors = {
        "#E0E6F8", "#D7EEF9", "#D7F9E9", "#E3F8F1", "#F8F0D5", "#F7F3E9", "#F9DED7", "#F8E5E0", "#E2E8F0", "#EBE8F9", "#F5F5DC"};
    // 与浅色一一对应的深色，亮度接近炭黑
    static const QList<QColor> dark_colors = {
        "#1C2236", "#182834", "#182C22", "#1A2B29", "#2C2616", "#28241A", "#321E1A", "#2D211E", "#1F252D", "#242034", "#28281A"};
    return dark ? dark_colors : light_colors;
}
