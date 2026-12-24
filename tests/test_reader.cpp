#include <QAction>
#include <QClipboard>
#include <QDoubleSpinBox>
#include <QSpinBox>
#include <QPushButton>
#include <QSplitter>
#include <QToolBar>
#include <QToolButton>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QScrollBar>
#include <QSettings>
#include <QTemporaryDir>
#include <QTimer>
#include <QtTest>

#include <memory>

#include "app_controller.h"
#include "novel_view.h"
#include "src/parser/chapter_parser.h"

static const QString kSentence = "夜色渐深，山间的风吹过竹林，他握紧了手中的长剑，心中思绪万千。\n";

// 通过窗口的公开信号和控件操作阅读器。
class reader
{
   public:
    reader()
    {
        const auto before = QApplication::topLevelWidgets();
        controller_ = std::make_unique<app_controller>();
        for (QWidget* widget : QApplication::topLevelWidgets())
        {
            auto* candidate = qobject_cast<main_window*>(widget);
            if (candidate != nullptr && !before.contains(widget))
            {
                window = candidate;
            }
        }
        controller_->run();
        view = window->findChild<novel_view*>();
        list = window->findChild<QListWidget*>("chapterList");
        search_input = window->findChild<QLineEdit*>("searchInput");
    }

    void open(const QString& path, const QString& regex = txtreader::parser::default_chapter_regex()) const
    {
        emit window->open_recent_file_triggered({{"filePath", path}, {"regex", regex}});
    }

    void open_and_wait(const QString& path) const
    {
        open(path);
        QTRY_VERIFY(view->last_displayed_chapter_index() >= 0);
        settle();
    }

    static void settle() { QTest::qWait(150); }

    [[nodiscard]] QStringList titles() const
    {
        QStringList result;
        for (int i = 0; i < list->count(); ++i)
        {
            result.append(list->item(i)->text());
        }
        return result;
    }

    [[nodiscard]] QAction* find_action(const QString& text) const
    {
        for (QAction* action : window->findChildren<QAction*>())
        {
            if (action->text() == text)
            {
                return action;
            }
        }
        return nullptr;
    }

    void click_action(const QString& text) const
    {
        QAction* action = find_action(text);
        QVERIFY2(action != nullptr, qPrintable(text));
        action->trigger();
    }

    void search(const QString& keyword) const
    {
        search_input->setText(keyword);
        QTest::keyClick(search_input, Qt::Key_Return);
        settle();
    }

    [[nodiscard]] QString copy_selection() const
    {
        QApplication::clipboard()->clear();
        view->copy_selection();
        return QApplication::clipboard()->text();
    }

    main_window* window = nullptr;
    novel_view* view = nullptr;
    QListWidget* list = nullptr;
    QLineEdit* search_input = nullptr;

   private:
    std::unique_ptr<app_controller> controller_;
};

class test_reader : public QObject
{
    Q_OBJECT

    QTemporaryDir dir_;

    QString write_book(const QString& name, int chapters, int sentences, const QString& last_line = {}) const
    {
        QString text;
        for (int i = 1; i <= chapters; ++i)
        {
            text += QString("第%1章 标题%1\n").arg(i) + kSentence.repeated(sentences) + (last_line.isEmpty() ? "" : last_line.arg(i) + "\n");
        }
        return write_file(name, text.toUtf8());
    }

    QString write_file(const QString& name, const QByteArray& data) const
    {
        QFile file(dir_.filePath(name));
        file.open(QIODevice::WriteOnly);
        file.write(data);
        return file.fileName();
    }

   private slots:
    void initTestCase() { QSettings::setPath(QSettings::NativeFormat, QSettings::UserScope, dir_.path()); }

    void init() { QSettings("TXTReader", "TXTReader").clear(); }

    void restores_position_exactly_across_reopens_data()
    {
        QTest::addColumn<int>("sentences");
        QTest::newRow("long chapters") << 60;
        QTest::newRow("chapters shorter than a page") << 1;
    }

    void restores_position_exactly_across_reopens()
    {
        QFETCH(int, sentences);
        const QString path = write_book("restore.txt", 40, sentences);
        txtreader::parser::ChapterPosition left;
        {
            reader r;
            r.open_and_wait(path);
            emit r.window->chapter_selected(20);
            r.settle();
            r.view->verticalScrollBar()->setValue(r.view->verticalScrollBar()->value() + 333);
            r.settle();
            left = r.view->reading_position();
            emit r.window->save_progress_requested();
        }
        QVERIFY(left.chapter_index >= 20);
        for (int i = 0; i < 3; ++i)
        {
            reader r;
            r.open_and_wait(path);
            QCOMPARE(r.view->reading_position().chapter_index, left.chapter_index);
            QCOMPARE(r.view->reading_position().offset, left.offset);
            emit r.window->save_progress_requested();
        }
    }

    void migrates_legacy_progress()
    {
        QString text;
        for (const char* title : {"第一百章 甲", "第一百零一章 乙", "第一百一十章 丙"})
        {
            text += QString(title) + "\n" + kSentence.repeated(60);
        }
        const QString path = write_file("legacy.txt", text.toUtf8());
        QSettings settings("TXTReader", "TXTReader");
        settings.beginGroup(QString(path.toUtf8().toBase64(QByteArray::Base64UrlEncoding)));
        settings.setValue("last_chapter_index", 1);
        settings.setValue("last_scroll_ratio", 0.0);
        settings.endGroup();
        settings.sync();

        reader r;
        r.open_and_wait(path);
        QCOMPARE(r.titles().value(r.view->reading_position().chapter_index), QString("第一百一十章 丙"));
    }

    void status_bar_shows_chapter_after_open()
    {
        reader r;
        r.open_and_wait(write_book("status.txt", 3, 60));
        QStringList labels;
        for (const QLabel* label : r.window->findChildren<QLabel*>())
        {
            labels.append(label->text().trimmed());
        }
        QVERIFY2(labels.contains("第1章 标题1"), qPrintable(labels.join("|")));
    }

    void font_change_keeps_position()
    {
        reader r;
        r.open_and_wait(write_book("font.txt", 5, 60));
        r.view->verticalScrollBar()->setValue(4000);
        const auto before = r.view->reading_position();
        r.window->findChild<QDoubleSpinBox*>()->setValue(48);    // 面板第一项是字号
        const auto after = r.view->reading_position();
        QCOMPARE(after.chapter_index, before.chapter_index);
        QVERIFY(qAbs(after.offset - before.offset) < 60);
    }

    void scrolls_through_whole_book_in_order_with_bounded_memory()
    {
        reader r;
        r.open_and_wait(write_book("scroll.txt", 60, 10));
        auto* bar = r.view->verticalScrollBar();
        int previous = 0;
        int most_loaded = 0;
        const auto check = [&](int direction)
        {
            const int current = r.view->reading_position().chapter_index;
            QVERIFY2(direction * (current - previous) >= 0 && qAbs(current - previous) <= 1,
                     qPrintable(QString("%1 -> %2").arg(previous).arg(current)));
            previous = current;
            most_loaded = qMax(most_loaded, r.view->last_displayed_chapter_index() - r.view->first_displayed_chapter_index() + 1);
        };
        for (int i = 0; i < 2000 && previous < 59; ++i)
        {
            bar->setValue(bar->value() + 300);
            QTest::qWait(3);
            check(1);
        }
        QCOMPARE(previous, 59);
        for (int i = 0; i < 2000 && bar->value() > 0; ++i)
        {
            bar->setValue(bar->value() - 300);
            QTest::qWait(3);
            check(-1);
        }
        QCOMPARE(previous, 0);
        QVERIFY2(most_loaded < 30, qPrintable(QString::number(most_loaded)));
    }

    void next_result_lands_on_each_match()
    {
        // 每章末尾一个命中，相邻章节会同时显示
        reader r;
        r.open_and_wait(write_book("search.txt", 6, 30, "玄铁令牌%1"));
        r.search("玄铁令牌");
        QList<int> visited;
        for (int i = 0; i < 6; ++i)
        {
            const auto position = r.view->reading_position();
            visited.append(position.chapter_index);
            r.click_action("下一个");
            r.settle();
        }
        QCOMPARE(visited, QList<int>({0, 1, 2, 3, 4, 5}));
        QCOMPARE(r.view->reading_position().chapter_index, 0);
    }

    void searching_missing_text_finds_nothing()
    {
        reader r;
        r.open_and_wait(write_file("english.txt", QByteArray("It was a dark and stormy night.\n").repeated(300)));
        r.search("中文");
        QVERIFY(!r.find_action("下一个")->isVisible());
        r.search("stormy");
        QVERIFY(r.find_action("下一个")->isVisible());
    }

    void one_return_press_searches_once()
    {
        reader r;
        QSignalSpy spy(r.window, &main_window::search_triggered);
        r.search_input->setText("x");
        QTest::keyClick(r.search_input, Qt::Key_Return);
        QCOMPARE(spy.count(), 1);
    }

    void selection_survives_loading_previous_chapter()
    {
        reader r;
        r.open_and_wait(write_book("select.txt", 3, 60));
        emit r.window->chapter_selected(1);
        r.settle();
        auto* bar = r.view->verticalScrollBar();
        bar->setValue(5000);
        QTest::mousePress(r.view->viewport(), Qt::LeftButton, {}, QPoint(100, 100));
        QMouseEvent move(QEvent::MouseMove, QPointF(400, 300), r.view->viewport()->mapToGlobal(QPointF(400, 300)), Qt::NoButton, Qt::LeftButton, {});
        QApplication::sendEvent(r.view->viewport(), &move);
        QTest::mouseRelease(r.view->viewport(), Qt::LeftButton, {}, QPoint(400, 300));
        const QString selected = r.copy_selection();
        QVERIFY(!selected.isEmpty());

        bar->setValue(5);
        r.settle();
        QCOMPARE(r.view->first_displayed_chapter_index(), 0);
        QCOMPARE(r.copy_selection(), selected);
    }

    void opening_second_file_discards_first()
    {
        const QString big = write_book("big.txt", 900, 100);
        const QString small = write_book("small.txt", 3, 5);
        reader r;
        r.open(big);
        r.open(small);
        r.settle();
        QTRY_COMPARE(r.list->count(), 3);
        QTest::qWait(500);
        QCOMPARE(r.list->count(), 3);
    }

    void latest_chapter_choice_wins()
    {
        reader r;
        r.open_and_wait(write_book("jump.txt", 60, 30));
        emit r.window->chapter_selected(5);
        emit r.window->chapter_selected(50);
        r.settle();
        QCOMPARE(r.view->first_displayed_chapter_index(), 50);
    }

    void invalid_stored_regex_does_not_stick()
    {
        reader r;
        r.open(write_book("regex.txt", 3, 5), "第(");
        QTRY_COMPARE(r.list->count(), 3);
        QCOMPARE(QSettings("TXTReader", "TXTReader").value("chapter_regex").toString(), txtreader::parser::default_chapter_regex());
    }

    void speed_buttons_apply_while_scrolling()
    {
        reader r;
        const auto running_interval = [&]()
        {
            for (QTimer* timer : r.window->findChildren<QTimer*>())
            {
                // 其余定时器的间隔都远大于自动滚动
                if (timer->isActive() && timer->interval() <= 100)
                {
                    return timer->interval();
                }
            }
            return -1;
        };
        r.click_action("自动滚动");
        QVERIFY(running_interval() > 0);
        for (QSpinBox* spin : r.window->findChildren<QSpinBox*>())
        {
            if (spin->suffix().contains("像素/秒"))
            {
                spin->setValue(100);
            }
        }
        QCOMPARE(running_interval(), 10);
    }

    void body_text_is_centered_with_margins_and_limited_width_data()
    {
        QTest::addColumn<int>("window_width");
        QTest::addColumn<int>("max_chars");
        QTest::newRow("narrow") << 700 << 40;
        QTest::newRow("wide") << 1920 << 20;
    }

    void body_text_is_centered_with_margins_and_limited_width()
    {
        QFETCH(int, window_width);
        QFETCH(int, max_chars);
        QSettings("TXTReader", "TXTReader").setValue("max_chars_per_line", max_chars);
        QFont font("Noto Sans CJK SC");
        font.setPointSizeF(20);
        QSettings("TXTReader", "TXTReader").setValue("view_font", font);

        reader r;
        r.open_and_wait(write_file("margins.txt", ("第1章 标题\n" + QString("国").repeated(3000)).toUtf8()));
        r.window->resize(window_width, 900);
        r.settle();
        r.view->verticalScrollBar()->setValue(400);

        QImage image(r.view->viewport()->size(), QImage::Format_ARGB32);
        image.fill(Qt::transparent);
        r.view->viewport()->render(&image, QPoint(), QRegion(), QWidget::RenderFlags());
        int left = image.width();
        int right = 0;
        for (int y = 0; y < image.height(); ++y)
        {
            for (int x = 0; x < image.width(); ++x)
            {
                if (qAlpha(image.pixel(x, y)) > 128)
                {
                    left = qMin(left, x);
                    right = qMax(right, x);
                }
            }
        }
        QVERIFY(left < right);
        QVERIFY2(left >= 30, qPrintable(QString::number(left)));
        const int right_margin = image.width() - right;
        QFont spaced = font;
        spaced.setLetterSpacing(QFont::AbsoluteSpacing, 1.5);
        const qreal char_width = QFontMetricsF(spaced).horizontalAdvance("国");
        QVERIFY2(qAbs(left - right_margin) <= char_width, qPrintable(QString("%1 %2").arg(left).arg(right_margin)));
        QVERIFY(right - left <= (max_chars * char_width) + 1);
    }

    void every_toolbar_item_fits_at_minimum_width_while_searching()
    {
        reader r;
        r.open_and_wait(write_book("toolbar.txt", 60, 30));
        r.window->resize(r.window->minimumSize());
        r.search("竹林");
        const auto* tool_bar = r.window->findChild<QToolBar*>();
        QVERIFY(!tool_bar->findChild<QToolButton*>("qt_toolbar_ext_button")->isVisible());
        QVERIFY(r.search_input->isVisible());
        for (const auto* button : tool_bar->findChildren<QToolButton*>(QString(), Qt::FindDirectChildrenOnly))
        {
            if (button->isVisible())
            {
                QCOMPARE(button->height(), r.search_input->height());
            }
        }
    }

    void sidebar_width_is_adjustable_and_remembered()
    {
        const QString path = write_book("sidebar.txt", 3, 5);
        int dragged_width = 0;
        {
            reader r;
            r.open_and_wait(path);
            QSplitterHandle* handle = r.window->findChild<QSplitter*>()->handle(1);
            const QPoint start = handle->rect().center();
            QTest::mousePress(handle, Qt::LeftButton, {}, start);
            QMouseEvent move(
                QEvent::MouseMove, start + QPointF(80, 0), handle->mapToGlobal(QPointF(start) + QPointF(80, 0)), Qt::NoButton, Qt::LeftButton, {});
            QApplication::sendEvent(handle, &move);
            QTest::mouseRelease(handle, Qt::LeftButton, {}, start);
            dragged_width = r.list->width();
            QVERIFY2(dragged_width > 300, qPrintable(QString::number(dragged_width)));
            QTRY_COMPARE_WITH_TIMEOUT(QSettings("TXTReader", "TXTReader").value("sidebar_width").toInt(), dragged_width, 2000);
        }
        reader r;
        r.open_and_wait(path);
        QCOMPARE(r.list->width(), dragged_width);
    }

    void welcome_page_opens_recent_file()
    {
        const QString path = write_book("welcome.txt", 3, 5);
        {
            reader r;
            QVERIFY(r.window->findChild<QPushButton*>("welcomeOpenButton")->isVisible());
            QVERIFY(!r.window->findChild<QListWidget*>("welcomeRecentList")->isVisible());
            r.open_and_wait(path);
            QVERIFY(!r.window->findChild<QPushButton*>("welcomeOpenButton")->isVisible());
        }
        reader r;
        auto* recent = r.window->findChild<QListWidget*>("welcomeRecentList");
        QCOMPARE(recent->count(), 1);
        QCOMPARE(recent->item(0)->text(), QString("welcome"));
        QTest::mouseClick(recent->viewport(), Qt::LeftButton, {}, recent->visualItemRect(recent->item(0)).center());
        QTRY_COMPARE(r.list->count(), 3);
    }

    void failed_open_returns_to_welcome_page()
    {
        reader r;
        r.open(write_file("empty.txt", {}));
        QTRY_VERIFY(r.window->findChild<QPushButton*>("welcomeOpenButton")->isVisible());
    }

    void theme_choice_is_applied_and_remembered()
    {
        const auto pick = [](const reader& r, const QString& name)
        {
            for (QToolButton* button : r.window->findChildren<QToolButton*>())
            {
                if (button->text() == name)
                {
                    button->click();
                }
            }
        };
        const auto background = [](const reader& r) { return r.window->grab().toImage().pixelColor(r.window->rect().center().x(), 60); };
        {
            reader r;
            QVERIFY(background(r).lightnessF() > 0.8);
            pick(r, "夜间");
            QVERIFY(background(r).lightnessF() < 0.2);
        }
        reader r;
        QVERIFY(background(r).lightnessF() < 0.2);
    }

    void body_and_labels_use_theme_text_color()
    {
        for (const auto& theme : reading_themes())
        {
            QSettings("TXTReader", "TXTReader").setValue("theme", theme.id);
            reader r;
            r.open_and_wait(write_book("colors.txt", 3, 30));
            r.view->verticalScrollBar()->setValue(600);
            const QImage image = r.view->grab().toImage().convertToFormat(QImage::Format_RGB32);
            bool found = false;
            for (int y = 0; y < image.height() && !found; ++y)
            {
                for (int x = 0; x < image.width() && !found; ++x)
                {
                    found = image.pixelColor(x, y) == theme.text;
                }
            }
            QVERIFY2(found, qPrintable(theme.id));
            for (const QLabel* label : r.window->findChildren<QLabel*>())
            {
                if (label->objectName() != "searchCount")
                {
                    QCOMPARE(label->palette().color(QPalette::WindowText), theme.text);
                }
            }
        }
    }

    void themes_are_readable()
    {
        const auto luminance = [](const QColor& color)
        {
            const auto linear = [](qreal c) { return c <= 0.03928 ? c / 12.92 : qPow((c + 0.055) / 1.055, 2.4); };
            return (0.2126 * linear(color.redF())) + (0.7152 * linear(color.greenF())) + (0.0722 * linear(color.blueF()));
        };
        const auto contrast = [&](const QColor& a, const QColor& b)
        {
            const qreal la = luminance(a);
            const qreal lb = luminance(b);
            return (qMax(la, lb) + 0.05) / (qMin(la, lb) + 0.05);
        };
        for (const auto& theme : reading_themes())
        {
            QVERIFY2(contrast(theme.text, theme.background) >= 7.0, qPrintable(theme.id));
            QVERIFY2(contrast(theme.muted_text, theme.background) >= 4.5, qPrintable(theme.id));
            QVERIFY2(contrast(theme.accent_text, theme.accent) >= 4.5, qPrintable(theme.id));
            QVERIFY2(contrast(theme.accent, theme.background) >= 4.5, qPrintable(theme.id));
        }
    }

    void full_screen_hides_chrome_and_search_shortcut_brings_it_back()
    {
        reader r;
        r.open_and_wait(write_book("full.txt", 3, 30));
        auto* tool_bar = r.window->findChild<QToolBar*>();
        r.window->activateWindow();
        QTest::keyClick(r.window, Qt::Key_F11);
        QTRY_VERIFY(r.window->isFullScreen());
        QVERIFY(!tool_bar->isVisible());
        QTest::keyClick(r.window, Qt::Key_F, Qt::ControlModifier);
        QTRY_VERIFY(r.search_input->hasFocus());
        QTest::keyClick(r.window, Qt::Key_Escape);
        QTRY_VERIFY(!r.window->isFullScreen());
        QVERIFY(tool_bar->isVisible());
    }

    void closing_without_tray_quits()
    {
        if (QSystemTrayIcon::isSystemTrayAvailable())
        {
            QSKIP("system tray available");
        }
        reader r;
        QSignalSpy spy(r.window, &main_window::application_quit_triggered);
        r.window->close();
        QCOMPARE(spy.count(), 1);
    }
};

QTEST_MAIN(test_reader)
#include "test_reader.moc"
