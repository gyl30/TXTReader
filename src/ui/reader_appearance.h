#pragma once

class QWidget;
struct app_theme;
struct reading_background;

void apply_reader_theme(QWidget* window, const app_theme& theme);
void apply_reader_paper(QWidget* window, const reading_background& paper);
