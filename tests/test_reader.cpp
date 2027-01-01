#include <functional>
#include <array>
#include <limits>
#include <QAction>
#include <QClipboard>
#include <QCryptographicHash>
#include <QFontInfo>
#include <QPushButton>
#include <QRandomGenerator>
#include <QSplitter>
#include <QTabBar>
#include <QToolBar>
#include <QToolButton>
#include <QLabel>
#include <QLayout>
#include <QLineEdit>
#include <QDialog>
#include <QListView>
#include <QMenu>
#include <QMessageBox>
#include <QPainter>
#include <QScopeGuard>
#include <QScreen>
#include <QScrollBar>
#include <QSettings>
#include <QTemporaryDir>
#include <QTimer>
#include <QWindow>
#include <QtTest>

#include <atomic>
#include <future>
#include <memory>

#include "app_controller.h"
#include "novel_view.h"
#include "src/parser/chapter_parser.h"
#include "src/ui/dialogs.h"
#include "settings_manager.h"
#include "src/ui/reading_background.h"
#include "src/ui/reading_layout.h"
#include "src/ui/reading_status_bar.h"
#include "src/ui/app_theme.h"
#include "src/ui/theme_icons.h"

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
        list = window->findChild<QListView*>("chapterList");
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
        for (int i = 0; i < list->model()->rowCount(); ++i)
        {
            result.append(list->model()->index(i, 0).data().toString());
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

    [[nodiscard]] QTimer* running_scroll_timer() const
    {
        for (QTimer* timer : window->findChildren<QTimer*>())
        {
            if (timer->isActive() && timer->interval() <= 100)
            {
                return timer;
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
    QListView* list = nullptr;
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

    void closing_immediately_keeps_the_last_progress_and_settings()
    {
        const QString path = write_book("immediate.txt", 2, 10);
        {
            settings_manager settings;
            settings.record_book_opened(path, "id", 10);
            settings.set_auto_scroll_speed(41);
            settings.set_auto_scroll_speed(42);
            settings.save_progress(path, "id", 123);
            settings.save_bookmarks(path, "id", {15, 92});
        }

        settings_manager restored;
        QCOMPARE(restored.get_auto_scroll_speed(), 42);
        QCOMPARE(settings_manager::prepare_book_open(path).progress.text_offset, 123);
        QCOMPARE(restored.load_content_progress("id").value_or(-1), 123);
        QCOMPARE(restored.load_bookmarks(path, "id"), QList<qsizetype>({15, 92}));
        QCOMPARE(restored.get_recent_files().first().toMap().value("filePath").toString(), path);
    }

    void preferences_are_visible_immediately_and_saved_together()
    {
        settings_manager settings;
        QSettings observer("TXTReader", "TXTReader");
        settings.set_theme_id("dark");
        settings.set_background_id("ink");
        settings.set_auto_scroll_speed(41);
        QCOMPARE(observer.value("theme").toString(), QString("dark"));
        QCOMPARE(observer.value("background/dark").toString(), QString("ink"));
        QCOMPARE(settings.get_background_id(), QString("ink"));

#ifdef Q_OS_LINUX
        // 直接读取文件，避免另一个 QSettings 实例看到同进程的内存副本。
        const auto contents = [&]
        {
            QFile file(observer.fileName());
            return file.open(QIODevice::ReadOnly) ? file.readAll() : QByteArray();
        };
        QCoreApplication::sendPostedEvents(nullptr, QEvent::UpdateRequest);
        QVERIFY(!contents().contains("auto_scroll_speed=41"));
        settings.set_auto_scroll_speed(42);
        QTRY_VERIFY(contents().contains("auto_scroll_speed=42"));

        settings.set_auto_scroll_speed(43);
        QCoreApplication::sendPostedEvents(nullptr, QEvent::UpdateRequest);
        QVERIFY(!contents().contains("auto_scroll_speed=43"));
        settings.save_bookmarks("book.txt", "id", {15, 92});
        QCoreApplication::sendPostedEvents(nullptr, QEvent::UpdateRequest);
        QVERIFY(contents().contains("15 92"));

        {
            settings_manager closing;
            closing.set_auto_scroll_speed(44);
            QCoreApplication::sendPostedEvents(nullptr, QEvent::UpdateRequest);
            QVERIFY(!contents().contains("auto_scroll_speed=44"));
        }
        QVERIFY(contents().contains("auto_scroll_speed=44"));
#endif
    }

    void saving_progress_flushes_both_keys_and_keeps_the_last_move()
    {
        const auto path = write_book("saving.txt", 3, 10);
        {
            settings_manager settings;
            settings.save_progress(path, "first", 23);
            settings.save_progress(path, "first", 74);
            QCOMPARE(settings.load_content_progress("first").value_or(-1), 74);
#ifdef Q_OS_LINUX
            const auto saved = [&]
            {
                QFile file(QSettings("TXTReader", "TXTReader").fileName());
                if (!file.open(QIODevice::ReadOnly))
                {
                    return false;
                }
                const auto bytes = file.readAll();
                return bytes.contains("last_text_offset=74") && bytes.contains("first=74");
            };
            QTRY_VERIFY(saved());
#endif
            settings.save_progress(path, "first", 105);
            settings.set_auto_scroll_speed(76);
        }
        settings_manager restored;
        QCOMPARE(settings_manager::prepare_book_open(path).progress.text_offset, 105);
        QCOMPARE(restored.load_content_progress("first").value_or(-1), 105);
        QCOMPARE(restored.get_auto_scroll_speed(), 76);
    }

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
        QImage page;
        {
            reader r;
            r.open_and_wait(path);
            emit r.window->chapter_selected(20);
            r.settle();
            r.view->verticalScrollBar()->setValue(r.view->verticalScrollBar()->value() + 333);
            r.settle();
            left = r.view->reading_position();
            page = r.view->viewport()->grab().toImage();
            emit r.window->save_progress_requested();
        }
        QVERIFY(left.chapter_index >= 20);
        for (int i = 0; i < 3; ++i)
        {
            reader r;
            r.open_and_wait(path);
            QCOMPARE(r.view->reading_position().chapter_index, left.chapter_index);
            QCOMPARE(r.view->reading_position().offset, left.offset);
            QCOMPARE(r.view->viewport()->grab().toImage(), page);
            emit r.window->save_progress_requested();
        }
    }

    // 打开后跳到指定章节并保存，返回离开时的位置。
    static txtreader::parser::ChapterPosition read_to_chapter(const QString& path, int chapter)
    {
        reader r;
        r.open_and_wait(path);
        emit r.window->chapter_selected(chapter);
        r.settle();
        r.view->verticalScrollBar()->setValue(r.view->verticalScrollBar()->value() + 333);
        r.settle();
        emit r.window->save_progress_requested();
        return r.view->reading_position();
    }

    static txtreader::parser::ChapterPosition reopened_position(const QString& path)
    {
        reader r;
        r.open_and_wait(path);
        return r.view->reading_position();
    }

    void keeps_progress_after_rename()
    {
        const QString old_path = write_book("rename-before.txt", 40, 60);
        const QString new_path = dir_.filePath("rename-after.txt");
        const auto left = read_to_chapter(old_path, 20);
        QVERIFY(QFile::rename(old_path, new_path));
        QCOMPARE(reopened_position(new_path), left);

        // 继续读，再改回原名：不能退回第一次离开的位置
        const auto left_again = read_to_chapter(new_path, 30);
        QVERIFY(left_again.chapter_index >= 30);
        QVERIFY(QFile::rename(new_path, old_path));
        QCOMPARE(reopened_position(old_path), left_again);
    }

    void renamed_book_keeps_its_rule_and_position_after_an_update()
    {
        const QString old_path = write_book("serial-before.txt", 40, 60);
        const QString new_path = dir_.filePath("serial-after.txt");
        const auto left = read_to_chapter(old_path, 20);
        QVERIFY(left.chapter_index >= 20);
        QVERIFY(QFile::rename(old_path, new_path));
        const QString regex = "^第(?!45章)[0-9]+章 .*";
        {
            reader r;
            r.open(new_path, regex);
            QTRY_COMPARE(r.view->reading_position(), left);
        }

        const QVariantList recent = settings_manager().get_recent_files();
        QCOMPARE(recent.size(), 1);
        QCOMPARE(recent.first().toMap().value("filePath").toString(), new_path);
        QCOMPARE(recent.first().toMap().value("regex").toString(), regex);
        QCOMPARE(write_book("serial-after.txt", 45, 60), new_path);
        settings_manager().set_chapter_regex(txtreader::parser::default_chapter_regex());
        reader r;
        emit r.window->open_recent_file_triggered(recent.first().toMap());
        QTRY_COMPARE(r.list->model()->rowCount(), 44);
        QTRY_COMPARE(r.view->reading_position(), left);
    }

    static QStringList recent_paths()
    {
        QStringList paths;
        for (const QVariant& recent : settings_manager().get_recent_files())
        {
            paths.append(recent.toMap().value("filePath").toString());
        }
        return paths;
    }

    void renamed_book_replaces_its_missing_recent_record()
    {
        const QString other = write_book("recent-other.txt", 3, 5);
        const QString old_path = write_book("recent-old.txt", 4, 5);
        const QString new_path = dir_.filePath("recent-new.txt");
        reader r;
        r.open_and_wait(other);
        r.open_and_wait(old_path);
        QCOMPARE(recent_paths(), QStringList({old_path, other}));
        QVERIFY(QFile::rename(old_path, new_path));
        r.open_and_wait(new_path);
        QCOMPARE(recent_paths(), QStringList({new_path, other}));
    }

    void recent_record_is_kept_when_file_exists_or_book_differs()
    {
        const QString first = write_book("copy-1.txt", 4, 5);
        const QString second = write_book("copy-2.txt", 4, 5);
        const QString missing = write_book("recent-missing.txt", 5, 5);
        reader r;
        r.open_and_wait(missing);
        r.open_and_wait(first);
        QVERIFY(QFile::remove(missing));
        r.open_and_wait(second);
        QCOMPARE(recent_paths(), QStringList({second, first, missing}));
    }

    void full_recent_list_keeps_other_books_after_rename()
    {
        reader r;
        QStringList expected;
        for (int i = 1; i <= 10; ++i)
        {
            expected.prepend(write_book(QString("full-%1.txt").arg(i), i, 5));
            r.open_and_wait(expected.first());
        }
        const QString renamed = dir_.filePath("full-renamed.txt");
        QVERIFY(QFile::rename(expected.first(), renamed));
        r.open_and_wait(renamed);
        expected.first() = renamed;
        QCOMPARE(recent_paths(), expected);
    }

    void failed_open_is_not_added_to_recent_files()
    {
        reader r;
        const QString regex = "^序章$";
        r.open(write_file("recent-empty.txt", {}), regex);
        QTRY_VERIFY(r.window->findChild<QLabel*>("statusChapter")->text().contains("文件没有正文"));
        QCOMPARE(settings_manager().get_chapter_regex(), regex);
        QVERIFY(recent_paths().isEmpty());
    }

    void keeps_progress_after_encoding_conversion()
    {
        const QString path = write_book("utf8.txt", 40, 60);
        const auto left = read_to_chapter(path, 20);
        QFile source(path);
        QVERIFY(source.open(QIODevice::ReadOnly));
        const QByteArray converted = QByteArray("\xEF\xBB\xBF") + source.readAll().replace("\n", "\r\n");
        QCOMPARE(reopened_position(write_file("converted.txt", converted)), left);
    }

    void keeps_progress_after_new_chapters_are_appended()
    {
        const QString path = write_book("serial.txt", 40, 60);
        const auto left = read_to_chapter(path, 20);
        QCOMPARE(reopened_position(write_book("serial.txt", 45, 60)), left);
    }

    void different_book_starts_from_beginning()
    {
        read_to_chapter(write_book("one.txt", 40, 60), 20);
        QCOMPARE(reopened_position(write_book("two.txt", 41, 60)).chapter_index, 0);
    }

    void keeps_path_progress_saved_by_previous_version()
    {
        const QString path = write_book("upgrade.txt", 40, 60);
        const auto left = read_to_chapter(path, 20);
        QSettings("TXTReader", "TXTReader").remove("content_progress");
        QCOMPARE(reopened_position(path), left);
        const QString moved = dir_.filePath("upgrade-moved.txt");
        QVERIFY(QFile::rename(path, moved));
        QCOMPARE(reopened_position(moved), left);
    }

    void opening_with_another_rule_preserves_the_legacy_progress_rule()
    {
        const auto path = write_book("legacy-rule.txt", 3, 20);
        QSettings settings("TXTReader", "TXTReader");
        settings.setValue("chapter_regex", "^旧章");
        settings.setValue(QString::fromLatin1(path.toUtf8().toBase64(QByteArray::Base64UrlEncoding)) + "/last_chapter_index", 1);
        const auto opening = settings_manager::prepare_book_open(path, QStringLiteral("^新章"));
        QVERIFY(opening.progress.legacy.has_value());
        QCOMPARE(opening.progress.legacy->regex, QString("^旧章"));
        QCOMPARE(opening.chapter_regex, QString("^新章"));
        QCOMPARE(settings.value("chapter_regex").toString(), opening.chapter_regex);
        settings.setValue("chapter_regex", "[");
        QCOMPARE(settings_manager::prepare_book_open(path).chapter_regex, txtreader::parser::default_chapter_regex());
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
        const auto* chapter = r.window->findChild<QLabel*>("statusChapter");
        QTRY_COMPARE(chapter->text(), QString("第1章 标题1"));    // 先显示几秒章节数提示
    }

    void status_notice_gives_way_to_chapter()
    {
        reading_status_bar bar;
        auto* chapter = bar.findChild<QLabel*>("statusChapter");
        bar.set_chapter("第一章");
        bar.show_notice("找到 3 个结果", 50);
        bar.set_chapter("第二章");
        QCOMPARE(chapter->text(), QString("找到 3 个结果"));
        QTRY_COMPARE(chapter->text(), QString("第二章"));
    }

    void long_chapter_title_does_not_widen_window()
    {
        reader r;
        const int before = r.window->minimumSizeHint().width();
        r.window->set_status_message(QString("长").repeated(500), "");
        QCOMPARE(r.window->minimumSizeHint().width(), before);
    }

    void classic_reader_shows_the_directory_without_a_tab_row()
    {
        reader r;
        r.open_and_wait(write_book("edges.txt", 30, 30));
        auto* tabs = r.window->findChild<QTabBar*>("sidebarTabs");
        QVERIFY(tabs && !tabs->isVisible());
        const auto* bar = r.window->findChild<QToolBar*>();
        QCOMPARE(r.list->mapTo(r.window, QPoint()).y(), bar->mapTo(r.window, QPoint(0, bar->height())).y());
        QCOMPARE(r.view->mapTo(r.window, QPoint()).y(), r.list->mapTo(r.window, QPoint()).y());
        QCOMPARE(r.list->width(), 250);
        QCOMPARE(r.window->findChild<QSplitter*>()->handleWidth(), 4);
        r.click_action("书签列表");
        QVERIFY(tabs->isVisible());
        tabs->setCurrentIndex(0);
        QVERIFY(!tabs->isVisible());
        QVERIFY(r.list->isVisible());
    }

    void search_highlight_follows_background()
    {
        for (const auto& background : reading_backgrounds())
        {
            QSettings("TXTReader", "TXTReader").setValue("background/light", background.id);
            reader r;
            r.open_and_wait(write_file("highlight.txt", QString("第1章 标题\n竹林一竹林一竹林\n").toUtf8()));
            r.search("竹林");
            reader::settle();
            const QImage image = r.window->grab().toImage();
            const QPoint origin = r.view->viewport()->mapTo(r.window, QPoint(0, 0));
            int accent = 0;
            int yellow = 0;
            for (int y = 0; y < r.view->viewport()->height(); ++y)
            {
                for (int x = 0; x < r.view->viewport()->width(); ++x)
                {
                    const QColor color = image.pixelColor(origin + QPoint(x, y));
                    accent += color == background.highlight ? 1 : 0;
                    yellow += color.hsvHue() >= 55 && color.hsvHue() <= 65 && color.hsvSaturation() > 140 ? 1 : 0;
                }
            }
            QVERIFY2(accent > 100, qPrintable(background.id));
            QCOMPARE(yellow, 0);
        }
    }

    void selected_text_stays_readable_over_search_matches()
    {
        reader r;
        r.open_and_wait(write_file("select-match.txt", QString("第1章 标题\n" + QString("竹林").repeated(400) + "\n").toUtf8()));
        r.search("竹林");
        auto* viewport = r.view->viewport();
        QTest::mousePress(viewport, Qt::LeftButton, {}, QPoint(viewport->width() / 2, 5));
        const QPoint end(viewport->width() / 2, viewport->height() - 5);
        QMouseEvent move(QEvent::MouseMove, end, viewport->mapToGlobal(end), Qt::NoButton, Qt::LeftButton, {});
        QApplication::sendEvent(viewport, &move);
        QVERIFY(r.copy_selection().size() > 20);

        const auto background = find_reading_background(settings_manager().get_background_id());
        const QImage image = viewport->grab().toImage();
        int unreadable = 0;
        for (int y = viewport->height() / 3; y < viewport->height() / 2; ++y)
        {
            for (int x = 0; x < image.width(); ++x)
            {
                unreadable += image.pixelColor(x, y) == background.text ? 1 : 0;
            }
        }
        QCOMPARE(unreadable, 0);
    }

    void body_is_lighter_than_the_same_text_as_a_heading()
    {
        reading_style style;
        style.font = QFont("Noto Sans CJK SC", 32);
        style.font.setWeight(QFont::Light);
        const auto light = QFontInfo(style.font).weight();
        style.font.setWeight(QFont::Normal);
        if (light >= QFontInfo(style.font).weight())
        {
            QSKIP("系统字体没有独立的细体字形");
        }

        // 模拟选择了带显式样式名的字体，标题和正文仍应按各自的字重布局。
        style.font.setStyleName("Bold");
        novel_view view;
        view.resize(800, 180);
        view.set_reading_style(style);
        view.show();
        const auto ink = [&](bool heading)
        {
            view.clear_content();
            view.append_chapter_content(0, QStringLiteral("第一章 Chapter 1"), heading);
            const QImage image = view.viewport()->grab().toImage();
            int pixels = 0;
            for (int y = 0; y < image.height(); ++y)
            {
                for (int x = 0; x < image.width(); ++x)
                {
                    pixels += qGray(image.pixel(x, y)) < 128;
                }
            }
            return pixels;
        };
        const int body = ink(false);
        QVERIFY(body > 0);
        QVERIFY(ink(true) > body);
    }

    void font_change_keeps_position()
    {
        reader r;
        r.open_and_wait(write_book("font.txt", 5, 60));
        r.view->verticalScrollBar()->setValue(4000);
        const auto before = r.view->reading_position();
        for (int i = 0; i < 10; ++i)
        {
            r.click_action("字体+");
        }
        const auto after = r.view->reading_position();
        QCOMPARE(after.chapter_index, before.chapter_index);
        QVERIFY(qAbs(after.offset - before.offset) < 60);
    }

    void reflow_keeps_the_original_line_until_the_reader_moves()
    {
        novel_view view;
        view.resize(780, 380);
        view.show();
        const auto style = settings_manager().get_reading_style();
        view.set_reading_style(style);
        const auto text = QStringLiteral("“船到哪儿了？”她翻开《江上夜航》，指着第 12 页的 café 和小船⛵。").repeated(300);
        view.append_chapter_content(0, text, false);
        for (int step : {17, 9})
        {
            view.scroll_by_lines(step);
            int inset = 0;
            const auto start = view.reading_position(&inset);
            QVERIFY(start.offset > 0);
            const auto original = view.viewport()->grab().toImage();
            for (int width : {870, 750, 960, 640, 780})
            {
                view.resize(width, 380);
                QCOMPARE(view.reading_position(), start);
            }
            int restored_inset = 0;
            QCOMPARE(view.top_line().start, start);
            QCOMPARE(view.reading_position(&restored_inset).offset, start.offset);
            QCOMPARE(restored_inset, inset);
            QCOMPARE(view.viewport()->grab().toImage(), original);
        }
    }

    void returning_to_a_layout_preserves_text_and_reopening_replaces_it()
    {
        novel_view view;
        view.resize(780, 380);
        view.show();
        auto style = settings_manager().get_reading_style();
        view.set_reading_style(style);
        view.append_chapter_content(0, kSentence.repeated(1200), false);
        const auto original = view.viewport()->grab().toImage();
        view.resize(930, 380);
        view.resize(780, 380);
        QCOMPARE(view.viewport()->grab().toImage(), original);
        auto wider = style;
        wider.font.setPointSizeF(style.font.pointSizeF() + 6);
        view.set_reading_style(wider);
        QVERIFY(view.viewport()->grab().toImage() != original);
        view.set_reading_style(style);
        QCOMPARE(view.viewport()->grab().toImage(), original);
        view.clear_content();
        view.append_chapter_content(0, QStringLiteral("另一本书。").repeated(12000), false);
        QVERIFY(view.viewport()->grab().toImage() != original);
    }

    void next_chapter_is_prepared_when_scrolling_near_the_boundary()
    {
        reader r;
        r.open_and_wait(write_book("near-end.txt", 5, 190));
        emit r.window->chapter_selected(2);
        r.settle();
        QCOMPARE(r.view->last_displayed_chapter_index(), 2);
        auto* bar = r.view->verticalScrollBar();
        const auto end = bar->maximum();
        QVERIFY(end > r.view->viewport()->height());
        bar->setValue(end - r.view->viewport()->height() / 4);
        QTRY_VERIFY(r.view->is_chapter_displayed(3));
        QVERIFY(bar->maximum() > end);
        QCOMPARE(r.view->reading_position().chapter_index, 2);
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

    void enlarging_window_fills_it_with_text()
    {
        reader r;
        r.window->resize(900, 300);
        r.open_and_wait(write_book("grow.txt", 60, 1));
        r.window->resize(900, 1400);
        QTRY_VERIFY(!r.view->needs_next_chapter());
    }

    void large_chapter_keeps_offsets_on_jump_resize_and_scroll()
    {
        novel_view view;
        view.resize(840, 400);
        reading_style style;
        style.font = QFont("Noto Sans CJK SC", 15);
        style.max_chars_per_line = 24;
        view.set_reading_style(style);
        view.show();
        const QString paragraph = "　短段落。\n\n";
        const auto text = paragraph.repeated(35000);
        view.append_chapter_content(0, text, false);
        const auto target = paragraph.size() * 30000 + 1;
        QVERIFY(view.scroll_to_top({0, target}));
        QCOMPARE(view.top_line().start.offset, target);
        QCOMPARE(view.top_line().length, 4);
        view.resize(920, 500);
        QCOMPARE(view.top_line().start.offset, target);

        auto* bar = view.verticalScrollBar();
        auto previous = target;
        for (int direction : {1, -1})
        {
            for (int i = 0; i < 500; ++i)
            {
                bar->setValue(bar->value() + direction * 25);
                const auto offset = view.reading_position().offset;
                const auto distance = direction * (offset - previous);
                QVERIFY(distance == 0 || distance == paragraph.size());
                previous = offset;
            }
        }
        QCOMPARE(previous, target);
        bar->setValue(bar->maximum());
        QVERIFY(view.reading_position().offset > text.size() - 1000);
        bar->setValue(0);
        QCOMPARE(view.reading_position().offset, 1);
    }

    void long_paragraph_splits_on_marks_and_graphemes()
    {
        const struct
        {
            QString text;
            int start;    // 相对 8192 字处的写入位置
            int split;    // 相对 8192 字处的预期断点
        } cases[] = {
            {"", 0, 0},
            {"。", -1, 0},
            {"。", 0, 0},
            {"?", -64, -63},
            {"。", -65, 0},
            {"。”", -5, -4},
            {"a b", -3, -1},
            {"\r", -1, 0},
            {"。\u0301", -5, 0},
            {"。\u0301", -1, -1},
            {"e\u0301", -1, -1},
            {"か\u3099", -1, -1},
            {"国\u302a", -1, -1},
            {"葛\U000E0100", -2, -2},
            {"☺\uFE0F", -1, -1},
            {"𠮷", -1, -1},
            {"👨‍👩‍👧", -4, -4},
            {"。👍🏽", -3, -2},
        };
        for (const auto& item : cases)
        {
            QString text(20000, u'国');
            text.replace(8192 + item.start, item.text.size(), item.text);
            reading_layout layout;
            layout.set_style({}, 700);
            layout.insert_chapter(0, text, false, false);
            const auto& blocks = layout.blocks();
            QCOMPARE(blocks.size(), 2);
            QCOMPARE(blocks[0].end, 8192 + item.split);
            QCOMPARE(blocks[1].start, blocks[0].end);
            QCOMPARE(blocks[1].end, text.size());
        }
    }

    void chapter_index_covers_every_trimmed_paragraph()
    {
        QString spaces;
        for (int code = 0; code <= 0xffff; ++code)
        {
            if (QChar(code).isSpace() && code != '\n')
            {
                spaces += QChar(code);
            }
        }
        QVERIFY(spaces.contains(QChar(0x3000)));
        QVERIFY(spaces.contains('\r'));

        // 段长跨越行尾查找的短行界限，首尾带各种空白，并夹杂空行。
        QString text;
        for (int i = 0; i < 4000; ++i)
        {
            const QChar space = spaces.at(i % spaces.size());
            text += QString(i % 4, space) + QString(i % 37, QChar(0x3001 + i)) + QString(i % 3, space) + (i % 5 ? "\n" : "\n\n");
        }
        for (const auto& source : {text, text + "末尾没有换行", QString(" \n　\r\n"), QString()})
        {
            QList<QPair<qsizetype, QString>> expected;
            qsizetype pos = 0;
            for (const auto& line : source.split('\n'))
            {
                const auto trimmed = QStringView(line).trimmed();
                if (!trimmed.isEmpty())
                {
                    expected.append({pos + (trimmed.data() - line.constData()), trimmed.toString()});
                }
                pos += line.size() + 1;
            }

            reading_style style;
            style.font = QFont("Noto Sans CJK SC", 15);
            reading_layout layout;
            layout.set_style(style, 700);
            layout.insert_chapter(0, source, false, false);
            QList<QPair<qsizetype, QString>> actual;
            for (const auto& block : layout.blocks())
            {
                const auto paragraphs = block.texts();
                QCOMPARE(paragraphs.size(), block.paragraph_count);
                for (const auto& para : paragraphs)
                {
                    actual.append({para.source_offset, para.text.mid(para.indent_length)});
                }
            }
            QCOMPARE(actual, expected);
        }
    }

    void measured_blocks_keep_positions_across_jumps_and_trimming()
    {
        reading_layout layout;
        layout.set_style({}, 580);
        const auto text = (kSentence + kSentence.repeated(3).trimmed() + '\n').repeated(950);
        layout.insert_chapter(1, text, false, false);
        layout.insert_chapter(2, text, false, false);
        layout.insert_chapter(0, text, false, true);
        const auto check_positions = [&]
        {
            qreal top = 0;
            for (qsizetype i = 0; i < layout.blocks().size(); ++i)
            {
                const auto height = layout.blocks()[i].height;
                QCOMPARE(layout.block_top(i), top);
                QCOMPARE(layout.index_at(top + 0.5), i);
                top += height;
                QCOMPARE(layout.index_at(top - 0.5), i);
            }
            QCOMPARE(layout.height(), top);
        };
        for (int i = 0; i < 29; ++i)
        {
            const auto y = layout.top_for_position({i % 3, i * 7537 % text.size()}, 650);
            QCOMPARE(layout.blocks()[layout.index_at(y)].chapter_index, i % 3);
            check_positions();
        }
        layout.trim_before(layout.top_for_position({1, 28000}, 650));
        QCOMPARE(layout.blocks().first().chapter_index, 1);
        layout.trim_after(layout.top_for_position({1, 60000}, 650));
        QCOMPARE(layout.blocks().last().chapter_index, 1);
        check_positions();
        layout.set_style({}, 741);
        check_positions();
    }

    void returning_to_an_earlier_layout_matches_a_fresh_one()
    {
        // 章节足够多，视口外的排版已被淘汰；第 2 章在两次缩放之间才加载。
        const auto chapter = [](int index)
        {
            QString text = QString("第%1章\n").arg(index);
            for (int i = 0; i < 60; ++i)
            {
                text += QString::number(i) + kSentence.trimmed().repeated(1 + (i + index) % 4) + '\n';
            }
            return text;
        };
        const auto fill = [&](novel_view& view, int first, int last)
        {
            for (int i = first; i <= last; ++i)
            {
                view.append_chapter_content(i, chapter(i), true);
            }
        };
        const auto styled = [](int size, qreal line_spacing = 1.5)
        {
            reading_style style;
            style.font = QFont("Noto Sans CJK SC", size);
            style.line_spacing = line_spacing;
            return style;
        };
        const auto matches_fresh_view = [&](novel_view& view, const reading_style& style, int last)
        {
            novel_view fresh;
            fresh.resize(view.size());
            fresh.set_reading_style(style);
            fresh.show();
            fill(fresh, 0, last);
            QCOMPARE(view.verticalScrollBar()->maximum(), fresh.verticalScrollBar()->maximum());
            for (int index = 0; index <= last; ++index)
            {
                view.scroll_to_top({index, 300});
                fresh.scroll_to_top({index, 300});
                QCOMPARE(view.verticalScrollBar()->value(), fresh.verticalScrollBar()->value());
                QCOMPARE(view.top_line().start, fresh.top_line().start);
                QCOMPARE(view.viewport()->grab().toImage(), fresh.viewport()->grab().toImage());
            }
        };

        novel_view view;
        view.resize(760, 500);
        view.set_reading_style(styled(15));
        view.show();
        fill(view, 0, 1);
        view.set_reading_style(styled(20));
        fill(view, 2, 5);
        view.set_reading_style(styled(15));
        matches_fresh_view(view, styled(15), 5);
        view.set_reading_style(styled(20));
        matches_fresh_view(view, styled(20), 5);
        view.set_reading_style(styled(20, 2));
        matches_fresh_view(view, styled(20, 2), 5);
        view.resize(640, 500);
        view.set_reading_style(styled(20));
        matches_fresh_view(view, styled(20), 5);
        view.resize(760, 500);
        matches_fresh_view(view, styled(20), 5);

        // 换书后同一章节号对应别的内容，不能沿用旧高度。
        view.clear_content();
        view.append_chapter_content(0, chapter(3), true);
        view.set_reading_style(styled(15));
        novel_view fresh;
        fresh.resize(760, 500);
        fresh.set_reading_style(styled(15));
        fresh.show();
        fresh.append_chapter_content(0, chapter(3), true);
        QCOMPARE(view.verticalScrollBar()->maximum(), fresh.verticalScrollBar()->maximum());
    }

    void centered_jumps_keep_the_target_line_across_mixed_paragraphs()
    {
        novel_view view;
        view.resize(760, 500);
        view.set_reading_style({});
        view.show();
        QString text;
        QList<qsizetype> starts;
        for (int i = 0; i < 2000; ++i)
        {
            starts.append(text.size());
            text += QString::number(i) + QString(i % 173, i % 2 ? QChar(u'山') : QChar(u'i')) + '\n';
        }
        view.append_chapter_content(0, text, false);
        for (int i = 0; i < 160; ++i)
        {
            const auto target = starts.at(100 + i * 257 % 1800);
            QVERIFY(view.scroll_to_center({0, target}));
            view.scroll_by_pages(0.5);
            QCOMPARE(view.reading_position().offset, target);
        }
    }

    void unbroken_text_preserves_selection_highlight_and_anchor()
    {
        novel_view view;
        view.resize(710, 460);
        reading_style style;
        style.font = QFont("Noto Sans CJK SC", 16);
        view.set_reading_style(style);
        view.show();
        const QString keyword = "风🌙起";
        const qsizetype target = 8190;
        const auto text = QString(target, QChar(u'山')) + keyword + QString(240000, QChar(u'月'));
        view.append_chapter_content(0, text, false);
        view.set_search_highlight(keyword, {0, target});
        QVERIFY(view.scroll_to_top({0, target}));
        const auto first = view.top_line();
        QVERIFY(first.start.offset <= target && first.start.offset + first.length > target);
        QVERIFY(!text.at(first.start.offset + first.length).isLowSurrogate());
        const auto paper = reading_backgrounds().first();
        const auto image = view.viewport()->grab().toImage();
        int highlighted_rows = 0;
        for (int y = 0; y < image.height(); ++y)
        {
            for (int x = 0; x < image.width(); ++x)
            {
                if (image.pixelColor(x, y) == paper.highlight)
                {
                    ++highlighted_rows;
                    break;
                }
            }
        }
        QVERIFY(highlighted_rows > 0);

        auto* area = view.viewport();
        const QPoint left(1, 3);
        QTest::mousePress(area, Qt::LeftButton, {}, left);
        QVERIFY(view.scroll_to_top({0, 210000}));
        const auto end = view.reading_position().offset;
        QMouseEvent move(QEvent::MouseMove, left, area->mapToGlobal(left), Qt::NoButton, Qt::LeftButton, {});
        QApplication::sendEvent(area, &move);
        QTest::mouseRelease(area, Qt::LeftButton, {}, left);
        QVERIFY(view.has_selected_text());
        view.copy_selection();
        QCOMPARE(QApplication::clipboard()->text(), text.mid(first.start.offset, end - first.start.offset));

        view.resize(550, 460);
        const auto resized = view.top_line();
        QVERIFY(resized.start.offset <= end && resized.start.offset + resized.length > end);
        style.font.setPointSize(19);
        view.set_reading_style(style);
        const auto enlarged = view.top_line();
        QVERIFY(enlarged.start.offset <= resized.start.offset && enlarged.start.offset + enlarged.length > resized.start.offset);
        QVERIFY(view.scroll_to_top(first.start));
        QCOMPARE(view.reading_position().chapter_index, 0);
    }

    void repeated_keyword_highlights_current_match_after_wrapping()
    {
        novel_view view;
        view.resize(710, 460);
        view.set_reading_style({});
        view.show();
        view.append_chapter_content(0, QString(30000, QChar(u'山')), false);
        QVERIFY(view.scroll_to_center({0, 8200}));
        view.set_search_highlight("山山", {0, 8200});
        const auto image = view.viewport()->grab().toImage();
        const auto highlight = reading_backgrounds().first().highlight;
        int highlighted = 0;
        for (int y = 0; y < image.height(); ++y)
        {
            for (int x = 0; x < image.width(); ++x)
            {
                highlighted += image.pixelColor(x, y) == highlight;
            }
        }
        QVERIFY(highlighted > 0);
    }

    void upward_page_uses_measured_previous_chapter_height()
    {
        novel_view view;
        view.resize(760, 530);
        view.set_reading_style({});
        view.show();
        const QString previous(22000, QChar('i'));
        const auto current = kSentence.repeated(200);
        view.append_chapter_content(0, previous, false);
        view.append_chapter_content(1, current, false);
        QVERIFY(view.scroll_to_top({1, 0}));
        view.scroll_by_pages(-1);
        const auto expected = view.top_line();
        QCOMPARE(expected.start.chapter_index, 0);

        view.clear_content();
        view.append_chapter_content(1, current, false);
        view.scroll_by_pages(-1);
        view.prepend_chapter_content(0, previous, false);
        QCOMPARE(view.top_line().start, expected.start);
        QCOMPARE(view.top_line().length, expected.length);
    }

    void tall_document_preserves_pixel_scrolling_and_reaches_last_line()
    {
        // 放大行距，以少量文字覆盖超过 int 像素的文档。
        novel_view view;
        view.resize(760, 530);
        reading_style style;
        style.font = QFont("Noto Sans CJK SC", 16);
        style.line_spacing = 6000;
        view.set_reading_style(style);
        view.show();
        const auto text = QString("山\n").repeated(30000);
        view.append_chapter_content(0, text, false);
        view.scroll_to_top({0, text.size()});
        QCOMPARE(view.reading_position().offset, text.size() - 2);
        view.scroll_by_lines(-2);
        QVERIFY(view.reading_position().offset < text.size() - 2);
        QVERIFY(view.reading_position().offset > text.size() - 20);
        QVERIFY(view.scroll_to_top({0, 0}));
        QCOMPARE(view.reading_position().offset, 0);
    }

    void dragging_above_first_line_selects_from_start()
    {
        novel_view view;
        view.resize(760, 530);
        view.set_reading_style({});
        view.show();
        view.append_chapter_content(0, QStringLiteral("山间明月"), false);
        auto* area = view.viewport();
        QTest::mousePress(area, Qt::LeftButton, {}, QPoint(600, 5));
        const QPointF above(600, -10);
        QMouseEvent move(QEvent::MouseMove, above, area->mapToGlobal(above), Qt::NoButton, Qt::LeftButton, {});
        QApplication::sendEvent(area, &move);
        QTest::mouseRelease(area, Qt::LeftButton, {}, above.toPoint());
        QVERIFY(view.has_selected_text());
        view.copy_selection();
        QCOMPARE(QApplication::clipboard()->text(), QString("　　山间明月"));
    }

    void search_highlight_is_quick_in_a_book_without_line_breaks()
    {
        reader r;
        r.open_and_wait(write_file("one-line.txt", kSentence.trimmed().repeated(600).toUtf8()));
        r.view->set_search_highlight("的", {0, 0});
        QElapsedTimer timer;
        timer.start();
        r.view->viewport()->grab();
        QVERIFY2(timer.elapsed() < 1000, qPrintable(QString::number(timer.elapsed())));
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
        QVERIFY(!r.find_action("下一个")->isEnabled());
        r.search("stormy");
        QVERIFY(r.find_action("下一个")->isVisible());
    }

    void one_return_press_searches_once()
    {
        reader r;
        r.open_and_wait(write_book("return.txt", 2, 10));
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
        QTRY_COMPARE(r.list->model()->rowCount(), 3);
        QTest::qWait(500);
        QCOMPARE(r.list->model()->rowCount(), 3);
    }

    void superseded_loads_do_not_replace_the_selected_book()
    {
        const auto stale = write_book("stale.txt", 250, 200);
        const auto current = write_book("current.txt", 4, 20);
        reader r;
        r.open(stale);
        r.open(stale);
        r.open_and_wait(current);
        QCOMPARE(r.titles().size(), 4);
        QCOMPARE(recent_paths(), QStringList{current});
        QCOMPARE(r.view->reading_position().chapter_index, 0);
    }

    void cancelled_load_does_not_publish_an_error_or_replace_the_book()
    {
        novel_manager manager;
        QList<novel_load_result> replies;
        connect(&manager, &novel_manager::file_loaded, this, [&](quint64, const novel_load_result& result) { replies.append(result); });
        manager.load_file(1, write_book("loaded.txt", 2, 20), txtreader::parser::default_chapter_regex(), {});
        manager.load_file(2, dir_.filePath("missing.txt"), txtreader::parser::default_chapter_regex(), {}, true);
        QCOMPARE(replies.size(), 1);
        QVERIFY(replies.first().document->chapter(1).view().startsWith(u"第2章"));
    }

    void chapter_snapshot_remains_valid_after_book_replacement()
    {
        novel_manager manager;
        std::optional<txtreader::parser::ChapterText> snapshot;
        connect(&manager, &novel_manager::file_loaded, this, [&](quint64 id, const novel_load_result& result)
        {
            if (id == 1)
            {
                snapshot = result.document->chapter(1);
            }
        });
        manager.load_file(1, write_book("source.txt", 3, 60), txtreader::parser::default_chapter_regex(), {});
        manager.load_file(3, write_book("replacement.txt", 1, 10), txtreader::parser::default_chapter_regex(), {});
        QVERIFY(snapshot);
        QCOMPARE(snapshot->view().toString(), QString("第2章 标题2\n") + kSentence.repeated(60));
    }

    void same_path_checks_body_and_chapter_rule_before_reuse()
    {
        const QString name = "same-path.txt";
        const auto body = kSentence.toUtf8().repeated(27000);
        QByteArray original = "第1章 原文\n";
        original += body + "第2章 终点\n" + body;
        const auto path = write_file(name, original);
        novel_manager manager;
        novel_load_result result;
        connect(&manager, &novel_manager::file_loaded, this, [&](quint64, const novel_load_result& loaded) { result = loaded; });
        const QString rule = txtreader::parser::default_chapter_regex();
        manager.load_file(1, path, rule, {});
        QCOMPARE(result.document->chapters.size(), 2);
        const auto first = result.document->content_id;
        manager.load_file(2, path, "^第1章.*", {});
        QCOMPARE(result.document->content_id, first);
        QCOMPARE(result.document->chapters.size(), 1);
        manager.load_file(3, path, rule, {});
        QCOMPARE(result.document->chapters.size(), 2);

        auto changed = original;
        changed.replace("终点", "改动");
        QCOMPARE(changed.size(), original.size());
        write_file(name, changed);
        manager.load_file(4, path, rule, {});
        QVERIFY(result.document->content_id != first);
        QCOMPARE(result.document->text, QString::fromUtf8(changed));
        QCOMPARE(result.document->chapters.last().title, QStringLiteral("第2章 改动"));
        changed.chop(body.size());
        write_file(name, changed);
        manager.load_file(5, path, rule, {});
        QCOMPARE(result.document->text, QString::fromUtf8(changed));
        changed.replace("\n", "\r\n");
        write_file(name, changed);
        const auto shortened = result.document->content_id;
        manager.load_file(6, path, rule, {});
        QCOMPARE(result.document->content_id, shortened);
        QVERIFY(QFile::remove(path));
        manager.load_file(7, path, rule, {});
        QVERIFY(!result.error.isEmpty());
        QVERIFY(!result.document);
    }

    void updated_book_matches_a_fresh_load_after_repeated_appends_and_rewrites()
    {
        novel_manager manager;
        novel_load_result loaded;
        connect(&manager, &novel_manager::file_loaded, this, [&](quint64, const auto& result) { loaded = result; });
        const QString body = kSentence.repeated(100000);
        const auto rule = txtreader::parser::default_chapter_regex();
        quint64 id = 0;
        const auto verify = [&](const QString& text)
        {
            loaded = {};
            const QString path = write_file("serial-update.txt", text.toUtf8());
            manager.load_file(++id, path, rule, {});
            QVERIFY(loaded.document);
            QString normalized = text;
            normalized.replace("\r\n", "\n").replace('\r', '\n');
            QCOMPARE(loaded.document->text, normalized);
            const auto raw = QByteArray::fromRawData(reinterpret_cast<const char*>(normalized.constData()), normalized.size() * sizeof(QChar));
            QCOMPARE(loaded.document->content_id, QString::fromLatin1(QCryptographicHash::hash(raw, QCryptographicHash::Sha1).toHex()));
        };
        QString text = QStringLiteral("第1章 开始\n") + body;
        verify(text);
        verify(text);
        text += QStringLiteral("\r\n第2章 月色🛶\r\n");
        verify(text);
        text += body;
        verify(text);
        text[10] = u'云';
        verify(text);
        verify(text.left(1000));
        verify(text);
    }

    void rule_change_rechecks_large_file()
    {
        const auto body = kSentence.toUtf8().repeated(60000);
        const QByteArray original = "第1章 原文\n" + body + "第2章 终点\n" + body;
        QVERIFY(QString::fromUtf8(original).size() > 2 * 1024 * 1024);
        const QString rule = txtreader::parser::default_chapter_regex();
        const QString custom = "^第2章.*";
        const QString name = "rule-change.txt";
        const auto path = write_file(name, original);
        const auto modified = QFileInfo(path).lastModified();

        // 改规则后的结果必须与重新打开同一份文件一致。
        const auto check = [&](const QByteArray& content, const QString& regex)
        {
            novel_manager reused;
            novel_manager fresh;
            novel_load_result actual;
            novel_load_result expected;
            connect(&reused, &novel_manager::file_loaded, this, [&](quint64, const novel_load_result& loaded) { actual = loaded; });
            connect(&fresh, &novel_manager::file_loaded, this, [&](quint64, const novel_load_result& loaded) { expected = loaded; });
            write_file(name, original);
            reused.load_file(1, path, rule, {});
            const auto before = actual;
            write_file(name, content);
            QFile file(path);
            QVERIFY(file.open(QIODevice::ReadWrite));
            QVERIFY(file.setFileTime(modified, QFileDevice::FileModificationTime));
            file.close();

            const saved_progress progress{before.document->text.size() - 10, {}};
            reused.load_file(2, path, regex, progress);
            fresh.load_file(1, path, regex, progress);
            QVERIFY(actual.error.isEmpty());
            QCOMPARE(actual.document->text, QString::fromUtf8(content));
            QCOMPARE(actual.document->content_id, expected.document->content_id);
            QCOMPARE(actual.document->content_id == before.document->content_id, content == original);
            QCOMPARE(actual.start_offset, expected.start_offset);
            QCOMPARE(actual.document->chapters.size(), expected.document->chapters.size());
            for (qsizetype i = 0; i < actual.document->chapters.size(); ++i)
            {
                QCOMPARE(actual.document->chapters[i].title, expected.document->chapters[i].title);
                QCOMPARE(actual.document->chapters[i].offset, expected.document->chapters[i].offset);
            }
            QCOMPARE(before.document->text, QString::fromUtf8(original));    // 界面仍持有的旧正文不受影响
        };
        auto rewritten = original;
        rewritten.replace("终点", "改动");
        QCOMPARE(rewritten.size(), original.size());
        for (const QByteArray& content : {original, rewritten, original + "第2章 追加\n" + body, original.chopped(body.size())})
        {
            check(content, custom);
            check(content, "第(");    // 非法规则
        }

        write_file(name, original);
        novel_manager manager;
        novel_load_result result;
        int count = 0;
        connect(&manager, &novel_manager::file_loaded, this,
                [&](quint64, const novel_load_result& loaded)
                {
                    result = loaded;
                    ++count;
                });
        manager.load_file(1, path, rule, {});
        std::atomic_bool cancelled = false;
        auto cancel = std::async(std::launch::async,
                                 [&]()
                                 {
                                     QThread::msleep(1);
                                     cancelled = true;
                                 });
        manager.load_file(2, path, "[^\\n]", {}, cancelled);    // 逐字匹配，取消前不可能完成
        cancel.get();
        QCOMPARE(count, 1);
        manager.load_file(3, path, custom, {});
        QCOMPARE(result.document->chapters.size(), 2);
        QCOMPARE(result.document->chapters.last().title, QStringLiteral("第2章 终点"));

        // 同一个窗口里反复增长、改写和还原，每次都换规则。
        const QByteArray grown = original + "第2章 追加\n" + body;
        const QByteArray regrown = QByteArray(grown).replace("追加", "改写");
        QCOMPARE(regrown.size(), grown.size());
        QString regex = custom;
        for (const QByteArray& content : {grown, grown, regrown, original, rewritten, original})
        {
            regex = regex == rule ? custom : rule;
            write_file(name, content);
            manager.load_file(4, path, regex, {});
            QCOMPARE(result.document->text, QString::fromUtf8(content));
            const auto expected = txtreader::parser::parse_chapters(result.document->text, regex);
            QCOMPARE(result.document->chapters.size(), expected.size());
            QCOMPARE(result.document->chapters.last().title, expected.last().title);
            QCOMPARE(result.document->chapters.last().offset, expected.last().offset);
        }

        QVERIFY(QFile::remove(path));
        manager.load_file(4, path, rule, {});
        QVERIFY(!result.error.isEmpty());
        QVERIFY(!result.document);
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
        QTRY_COMPARE(r.list->model()->rowCount(), 3);
        QCOMPARE(QSettings("TXTReader", "TXTReader").value("chapter_regex").toString(), txtreader::parser::default_chapter_regex());
    }

    void high_speed_scrolling_stops_without_moving_past_the_end()
    {
        QSettings("TXTReader", "TXTReader").setValue("auto_scroll_speed", 0);
        QCOMPARE(settings_manager().get_auto_scroll_speed(), 3);
        reader r;
        r.open_and_wait(write_book("fast-scroll.txt", 1, 60));
        auto* bar = r.view->verticalScrollBar();
        QVERIFY(bar->maximum() > 1);
        bar->setValue(bar->maximum() - 1);
        auto* scroll = r.find_action("自动滚动");
        scroll->trigger();
        QTRY_VERIFY(!scroll->isChecked());
        QCOMPARE(bar->value(), bar->maximum());
    }

    void fast_scrolling_groups_pixels_near_the_display_refresh_interval_data()
    {
        QTest::addColumn<int>("ms_per_pixel");
        QTest::newRow("two-pixels") << 9;
        QTest::newRow("round-down") << 6;
        QTest::newRow("round-up") << 5;
    }

    void fast_scrolling_groups_pixels_near_the_display_refresh_interval()
    {
        QFETCH(int, ms_per_pixel);
        QSettings("TXTReader", "TXTReader").setValue("auto_scroll_speed", ms_per_pixel);
        reader r;
        r.open_and_wait(write_book("scroll-cadence.txt", 3, 60));
        auto* bar = r.view->verticalScrollBar();
        const int start = bar->value();
        r.click_action("自动滚动");
        QTimer* timer = r.running_scroll_timer();
        QVERIFY(timer);
        QVERIFY(QMetaObject::invokeMethod(timer, "timeout"));
        const int distance = bar->value() - start;
        QVERIFY(distance > 0);
        const qreal refresh = r.window->screen()->refreshRate();
        const qreal frame = 1000.0 / (refresh > 0 ? refresh : 60);
        const qreal scale = r.view->viewport()->devicePixelRatioF();
        const auto integral = [scale](int pixels) { return qFuzzyCompare(pixels * scale, qreal(qRound(pixels * scale))); };
        const int nearest = qRound(frame / ms_per_pixel);
        const bool aligned = integral(distance);
        if (nearest == 3 && qFuzzyCompare(scale, 1.5))
        {
            QVERIFY(aligned);
        }
        const qreal tolerance = aligned && !integral(nearest) ? ms_per_pixel : ms_per_pixel / 2.0;
        QVERIFY(qAbs(distance * ms_per_pixel - qMax(frame, qreal(ms_per_pixel))) <= tolerance);
        QCOMPARE(timer->interval(), distance * ms_per_pixel);
    }

    void speed_buttons_apply_while_scrolling()
    {
        reader r;
        const auto running_interval = [&]()
        {
            const auto* timer = r.running_scroll_timer();
            return timer ? timer->interval() : -1;
        };
        r.open_and_wait(write_book("speed.txt", 5, 60));
        r.click_action("自动滚动");
        QVERIFY(running_interval() > 0);
        const int interval = running_interval();
        r.click_action("加速");
        QCOMPARE(running_interval(), interval - 1);
        r.click_action("减速");
        r.click_action("减速");
        QCOMPARE(running_interval(), interval + 1);
        r.click_action("停止滚动");
        QCOMPARE(running_interval(), -1);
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
                if (qGray(image.pixel(x, y)) < 128)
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
        QVERIFY2(qAbs(left - right_margin) <= char_width / 4, qPrintable(QString("%1 %2").arg(left).arg(right_margin)));
        QVERIFY(right - left <= (max_chars * char_width) + 1);
    }

    void recent_list_requires_confirmation_and_defaults_to_cancel()
    {
        reader r;
        const auto first = write_book("first.txt", 3, 6);
        const auto second = write_book("second.txt", 4, 7);
        r.open_and_wait(first);
        r.open_and_wait(second);
        const auto before = recent_paths();
        QCOMPARE(before.size(), 2);
        auto* menu = r.find_action("最近")->menu();
        for (const bool accept : {false, true})
        {
            menu->aboutToShow();
            auto* clear = menu->actions().last();
            QCOMPARE(clear->text(), QString("清空列表"));
            QTimer::singleShot(0, r.window, [accept]()
            {
                auto* box = qobject_cast<QMessageBox*>(QApplication::activeModalWidget());
                QVERIFY(box);
                const bool cancel_by_default = box->defaultButton() == box->button(QMessageBox::Cancel);
                const bool shows_count = box->text().contains("2 条");
                box->button(accept ? QMessageBox::Ok : QMessageBox::Cancel)->click();
                QVERIFY(cancel_by_default);
                QVERIFY(shows_count);
            });
            clear->trigger();
            QCOMPARE(recent_paths(), accept ? QStringList{} : before);
        }
        QVERIFY(QFile::exists(first));
        QVERIFY(QFile::exists(second));
    }

    void classic_toolbar_keeps_actions_and_search_on_one_row()
    {
        reader r;
        r.open_and_wait(write_book("toolbar.txt", 60, 30));
        QCOMPARE(r.window->findChildren<QToolBar*>().size(), 1);
        auto* bar = r.window->findChild<QToolBar*>();
        const auto actions = bar->actions();
        QStringList labels;
        for (const auto* action : actions)
        {
            if (!action->text().isEmpty())
            {
                labels.append(action->text());
                QCOMPARE(action->menu() != nullptr, action->text() == "最近");
            }
        }
        QCOMPARE(labels, QStringList({"打开", "最近", "目录", "设置字体", "字体+", "字体-", "行距+", "行距-", "字距+", "字距-",
                                      "自动滚动", "加速", "减速", "动态背景", "切换背景", "切换主题", "上一个", "下一个"}));
        QCOMPARE(r.find_action("切换主题")->shortcut(), QKeySequence("Ctrl+T"));
        for (const char* name : {"上一章", "下一章", "章节规则", "全屏"})
        {
            auto* action = r.find_action(name);
            QVERIFY(action && !actions.contains(action));
            QVERIFY(r.window->actions().contains(action));
        }
        QCOMPARE(r.find_action("章节规则")->shortcut(), QKeySequence("Ctrl+R"));
        QCOMPARE(r.find_action("全屏")->shortcut(), QKeySequence("Ctrl+P"));
        QVERIFY(r.search_input->isVisible());
        QVERIFY(bar->isAncestorOf(r.search_input));
        for (const bool active : {false, true})
        {
            if (active)
            {
                r.click_action("自动滚动");
            }
            reader::settle();
            for (auto* action : actions)
            {
                if (!action->text().isEmpty())
                {
                    QVERIFY2(bar->widgetForAction(action)->isVisible(), qPrintable(action->text()));
                    const auto rect = bar->actionGeometry(action);
                    QVERIFY(rect.contains(QPoint(rect.center().x(), r.search_input->geometry().center().y())));
                }
            }
        }
        r.click_action("停止滚动");
        r.window->resize(r.window->minimumSize());
        reader::settle();
        QTest::keyClick(r.window, Qt::Key_Slash);
        QTRY_VERIFY(r.search_input->hasFocus());
        QVERIFY(!r.search_input->visibleRegion().isEmpty());
        QVERIFY(!bar->findChild<QToolButton*>("qt_toolbar_ext_button")->isVisible());
        QTest::keyClick(r.search_input, Qt::Key_Escape);
        QVERIFY(!r.search_input->hasFocus());
        QVERIFY(r.search_input->isVisible());
    }

    void search_field_stays_in_place_while_editing()
    {
        reader r;
        r.open_and_wait(write_book("field.txt", 3, 20, "暗号%1"));
        auto* bar = r.window->findChild<QToolBar*>();
        auto* previous = bar->widgetForAction(r.find_action("上一个"));
        for (const int width : {1, 1800})
        {
            r.window->resize(width, 540);
            reader::settle();
            const QRect field = r.search_input->geometry();
            const QRect button = previous->geometry();
            QVERIFY(field.width() >= 120);
            r.search("暗号");
            QCOMPARE(r.search_input->geometry(), field);
            QCOMPARE(previous->geometry(), button);
            const auto* count = bar->findChild<QLabel*>("toolbarSearchCount");
            QVERIFY(count && count->isVisible());
            QTRY_COMPARE(count->text(), QString("1/3"));
            r.click_action("下一个");
            QCOMPARE(count->text(), QString("2/3"));
            const auto long_word = QString("一段很长的搜索内容").repeated(4);
            r.search_input->setText(long_word);
            QVERIFY(r.search_input->toolTip().contains(long_word));
            r.search_input->clear();
            reader::settle();
            QVERIFY(count->text().isEmpty());
            QCOMPARE(r.search_input->geometry(), field);
            QCOMPARE(previous->geometry(), button);
        }
    }

    void toolbar_switches_all_commands_together()
    {
        reader r;
        r.open_and_wait(write_book("toolbar-icons.txt", 5, 40));
        auto* bar = r.window->findChild<QToolBar*>();
        const auto check = [&](Qt::ToolButtonStyle expected)
        {
            QCOMPARE(bar->toolButtonStyle(), expected);
            QVERIFY(!bar->findChild<QToolButton*>("qt_toolbar_ext_button")->isVisible());
            QVERIFY(r.search_input->isVisible());
            QVERIFY(bar->rect().contains(r.search_input->geometry()));
            int count = 0;
            for (auto* action : bar->actions())
            {
                if (action->text().isEmpty())
                {
                    continue;
                }
                auto* button = qobject_cast<QToolButton*>(bar->widgetForAction(action));
                QVERIFY2(button && button->isVisible() && bar->rect().contains(button->geometry()), qPrintable(action->text()));
                QCOMPARE(button->toolButtonStyle(), expected);
                QVERIFY(!button->toolTip().isEmpty());
                const auto image = button->icon().pixmap(24).toImage();
                QVERIFY2(!image.isNull(), qPrintable(action->text()));
                QImage blank(image.size(), image.format());
                blank.fill(Qt::transparent);
                QVERIFY2(image != blank, qPrintable(action->text()));
                ++count;
            }
            QCOMPARE(count, 18);
        };

        r.window->resize(1, 1);
        reader::settle();
        QCOMPARE(r.window->size(), r.window->minimumSize());
        check(Qt::ToolButtonIconOnly);
        auto* scroll = bar->widgetForAction(r.find_action("自动滚动"));
        const auto icon = r.find_action("自动滚动")->icon();
        QVERIFY(icon.pixmap(24, QIcon::Normal, QIcon::Off).toImage() != icon.pixmap(24, QIcon::Normal, QIcon::On).toImage());
        QTest::mouseClick(scroll, Qt::LeftButton);
        QVERIFY(r.find_action("停止滚动"));
        QTest::mouseClick(scroll, Qt::LeftButton);
        QVERIFY(r.find_action("自动滚动"));

        r.search_input->setText("测试");
        for (int i = 0; i < app_themes().size(); ++i)
        {
            QTest::mouseClick(bar->widgetForAction(r.find_action("切换主题")), Qt::LeftButton);
            reader::settle();
            check(Qt::ToolButtonIconOnly);
        }
        r.click_action("搜索");
        QCOMPARE(r.window->focusWidget(), r.search_input);
        r.window->resize(2000, 600);
        reader::settle();
        check(Qt::ToolButtonTextOnly);
        QCOMPARE(r.window->focusWidget(), r.search_input);

        // 文字模式下切换主题，缩窄后图标须使用新主题的颜色
        for (int i = 0; i < app_themes().size(); ++i)
        {
            r.window->resize(2000, 600);
            reader::settle();
            check(Qt::ToolButtonTextOnly);
            r.click_action("切换主题");
            r.window->resize(1, 1);
            reader::settle();
            check(Qt::ToolButtonIconOnly);
            const QColor color = bar->palette().color(QPalette::ButtonText);
            for (const auto state : {QIcon::Off, QIcon::On})
            {
                const QImage image = r.find_action("自动滚动")->icon().pixmap(128, QIcon::Normal, state).toImage();
                int solid = 0;
                for (int y = 0; y < image.height(); ++y)
                {
                    for (int x = 0; x < image.width(); ++x)
                    {
                        const QColor pixel = image.pixelColor(x, y);
                        if (pixel.alpha() == 255)
                        {
                            QCOMPARE(pixel.name(), color.name());
                            ++solid;
                        }
                    }
                }
                QVERIFY(solid > 0);
            }
        }
        QCOMPARE(r.search_input->text(), QString("测试"));
    }

    void toolbar_tracks_application_font_without_a_theme_switch()
    {
        const auto original = QApplication::font();
        const auto restore = qScopeGuard([original] { QApplication::setFont(original); });
        QSettings("TXTReader", "TXTReader").setValue("theme", "xp");
        reader r;
        r.open_and_wait(write_book("font-update.txt", 3, 20));
        auto* bar = r.window->findChild<QToolBar*>();
        auto* next = bar->widgetForAction(r.find_action("下一个"));
        r.search("竹林");
        auto larger = original;
        const int pixels = QFontInfo(original).pixelSize() + 5;
        larger.setPixelSize(pixels);
        QApplication::setFont(larger);
        reader::settle();
        QCOMPARE(QFontInfo(r.search_input->font()).pixelSize(), pixels);
        QCOMPARE(QFontInfo(next->font()).pixelSize(), pixels);
        QCOMPARE(r.search_input->text(), QString("竹林"));
        r.window->resize(1, 1);
        reader::settle();
        QVERIFY(next->isVisible());
        QVERIFY(bar->rect().contains(next->geometry()));
        QVERIFY(!bar->findChild<QToolButton*>("qt_toolbar_ext_button")->isVisible());
    }

    void theme_switch_keeps_toolbar_button_geometry()
    {
        reader r;
        r.open_and_wait(write_book("toolbar-themes.txt", 3, 30));
        auto* bar = r.window->findChild<QToolBar*>();
        const auto geometry = [&]()
        {
            QList<QRect> buttons;
            for (auto* action : bar->actions())
            {
                if (action->text().isEmpty())
                {
                    continue;
                }
                QRect rect = bar->actionGeometry(action);
                // XP 边框较宽，搜索框右侧的按钮以工具栏右边缘为参照。
                if (rect.left() > r.search_input->geometry().right())
                {
                    rect.translate(-bar->width(), 0);
                }
                buttons.append(rect);
            }
            return buttons;
        };
        reader::settle();
        const int height = bar->height();
        const auto buttons = geometry();
        for (int i = 0; i < app_themes().size(); ++i)
        {
            r.click_action("切换主题");
            reader::settle();
            QCOMPARE(bar->height(), height);
            QCOMPARE(geometry(), buttons);
        }
    }

    void xp_theme_styles_toolbar_sidebar_and_scrollbar()
    {
        QSettings("TXTReader", "TXTReader").setValue("theme", "xp");
        reader r;
        r.open_and_wait(write_book("xp.txt", 80, 30));
        r.window->resize(r.window->minimumSize());
        reader::settle();
        auto* tool_bar = r.window->findChild<QToolBar*>();
        QVERIFY(!tool_bar->findChild<QToolButton*>("qt_toolbar_ext_button")->isVisible());

        const QImage image = r.window->grab().toImage();
        const auto color_at = [&](const QWidget* widget, const QPoint& point) { return image.pixelColor(widget->mapTo(r.window, point)); };
        QVERIFY(color_at(tool_bar, {1, tool_bar->height() - 4}) != QColor(Qt::white));
        const QWidget* rows = r.list->viewport();
        QCOMPARE(color_at(rows, {rows->width() - 4, r.list->visualRect(r.list->model()->index(0, 0)).center().y()}), QColor("#316AC5"));
        QCOMPARE(color_at(rows, {rows->width() - 4, r.list->visualRect(r.list->model()->index(2, 0)).center().y()}), QColor("#D6DFF7"));

        // 箭头图片能从资源里加载
        const QScrollBar* bar = r.list->verticalScrollBar();
        QVERIFY(bar->isVisible());
        bool arrow_found = false;
        for (int y = 0; y < 17; ++y)
        {
            for (int x = 0; x < bar->width(); ++x)
            {
                arrow_found = arrow_found || color_at(bar, {x, y}) == QColor("#4D6185");
            }
        }
        QVERIFY(arrow_found);
    }

    void reading_area_is_one_plain_surface()
    {
        for (const auto& background : reading_backgrounds())
        {
            QSettings("TXTReader", "TXTReader").setValue("background/light", background.id);
            reader r;
            r.open_and_wait(write_book("surface.txt", 3, 60));
            r.window->resize(1900, 800);
            reader::settle();
            r.view->verticalScrollBar()->setValue(0);
            const QImage image = r.window->grab().toImage();
            const QWidget* viewport = r.view->viewport();
            const auto color_at = [&](int x, int y) { return image.pixelColor(viewport->mapTo(r.window, QPoint(x, y))); };
            for (int x = 0; x < viewport->width(); ++x)
            {
                QCOMPARE(color_at(x, 2), background.color);
            }
            bool heading_found = false;
            for (int y = 0; y < viewport->height() / 3 && !heading_found; ++y)
            {
                for (int x = 0; x < viewport->width() && !heading_found; ++x)
                {
                    heading_found = color_at(x, y) == background.heading;
                }
            }
            QVERIFY2(heading_found, qPrintable(background.id));
        }
    }

    void title_bar_replaces_system_frame()
    {
        reader r;
        r.open_and_wait(write_book("frame.txt", 3, 30));
        QVERIFY(r.window->windowFlags().testFlag(Qt::FramelessWindowHint));
        auto* bar = r.window->findChild<QWidget*>("titleBar");
        QCOMPARE(bar->findChild<QLabel*>("windowTitle")->text(), r.window->windowTitle());
        QVERIFY(bar->mapTo(r.window, QPoint(0, bar->height())).y() <= r.window->findChild<QToolBar*>()->mapTo(r.window, QPoint(0, 0)).y());

        auto* maximize = bar->findChild<QToolButton*>("windowMaximize");
        maximize->click();
        QTRY_VERIFY(r.window->isMaximized());
        QCOMPARE(maximize->toolTip(), QString("还原"));
        QCOMPARE(r.window->contentsMargins(), QMargins());
        QTest::mouseDClick(bar, Qt::LeftButton, {}, QPoint(200, bar->height() / 2));
        QTRY_VERIFY(!r.window->isMaximized());
        QVERIFY(r.window->contentsMargins().left() > 0);

        QTest::keyClick(r.window, Qt::Key_P, Qt::ControlModifier);
        QTRY_VERIFY(r.window->isFullScreen());
        QVERIFY(!bar->isVisible());
        QTest::keyClick(r.window, Qt::Key_P, Qt::ControlModifier);
        QTRY_VERIFY(bar->isVisible());

        QSignalSpy quit(r.window, &main_window::application_quit_triggered);
        bar->findChild<QToolButton*>("windowClose")->click();
        QCOMPARE(quit.count(), 1);
    }

    void title_bar_buttons_fill_the_corner()
    {
        for (const auto& theme : app_themes())
        {
            QSettings("TXTReader", "TXTReader").setValue("theme", theme.id);
            reader r;
            const auto* bar = r.window->findChild<QWidget*>("titleBar");
            QCOMPARE(bar->height(), theme.title_bar.height);
            auto* close = bar->findChild<QToolButton*>("windowClose");
            const bool lights = theme.title_bar.buttons == window_button_style::lights;
            const QSize smallest = lights ? QSize(20, 22) : QSize(28, 26);
            QCOMPARE(close->size().expandedTo(smallest), close->size());
            QCOMPARE(close->x() < bar->width() / 2, lights);
            const auto* tool_bar = r.window->findChild<QToolBar*>();
            QVERIFY2(!tool_bar->findChild<QToolButton*>("qt_toolbar_ext_button")->isVisible(), qPrintable(theme.id));
            r.window->showMaximized();
            QTRY_VERIFY(r.window->isMaximized());
            reader::settle();
            if (!lights && theme.title_bar.button_margin == 0)
            {
                QCOMPARE(r.window->childAt(r.window->width() - 1, 0), close);
            }
        }
    }

    void resize_cursor_returns_to_the_widget_under_the_pointer()
    {
        reader r;
        r.open_and_wait(write_book("resize-cursor.txt", 3, 30));
        auto* handle = r.window->windowHandle();
        const QPoint edge(handle->width() - 2, handle->height() / 2);
        QTest::mouseMove(handle, edge);
        QCOMPARE(handle->cursor().shape(), Qt::SizeHorCursor);
        QTest::mousePress(handle, Qt::LeftButton, {}, edge);
        QTest::mouseRelease(handle, Qt::LeftButton, {}, edge);
        QTest::mouseMove(handle, r.view->mapTo(r.window, r.view->rect().center()));
        QCOMPARE(handle->cursor().shape(), Qt::ArrowCursor);
        QTest::mouseMove(handle, r.search_input->mapTo(r.window, r.search_input->rect().center()));
        QCOMPARE(handle->cursor().shape(), Qt::IBeamCursor);
        QTest::mouseMove(handle, QPoint(handle->width() - 2, handle->height() - 2));
        QCOMPARE(handle->cursor().shape(), Qt::SizeFDiagCursor);
    }

    void only_resizable_dialogs_can_be_dragged_larger()
    {
        reader r;
        const auto edge_accepts_mouse = [](const std::function<void()>& open_dialog)
        {
            bool accepts = false;
            QTimer::singleShot(50,
                               [&]
                               {
                                   auto* dialog = QApplication::activeModalWidget();
                                   const auto* edge = dialog->childAt(dialog->width() - 1, dialog->height() / 2);
                                   accepts = edge != nullptr && edge->cursor().shape() == Qt::SizeHorCursor;
                                   dialog->close();
                               });
            open_dialog();
            return accepts;
        };
        QVERIFY(edge_accepts_mouse([&r] { choose_font(r.window, "提示", QFont()); }));
        QVERIFY(!edge_accepts_mouse([&r] { show_warning(r.window, "提示", "内容"); }));
    }

    void window_title_shows_book_name()
    {
        reader r;
        const QString application_title = r.window->windowTitle();
        auto* title = r.window->findChild<QLabel*>("windowTitle");
        QVERIFY(title);
        const int width = r.window->minimumSizeHint().width();
        r.open_and_wait(write_book("三体.第一部.txt", 3, 30));
        QCOMPARE(r.window->windowTitle(), QString("三体.第一部"));
        QCOMPARE(title->text(), r.window->windowTitle());

        r.open_and_wait(write_book(QString("长").repeated(80) + ".txt", 3, 30));
        QCOMPARE(r.window->windowTitle(), QString("长").repeated(80));
        QCOMPARE(title->text(), r.window->windowTitle());
        QCOMPARE(r.window->minimumSizeHint().width(), width);

        r.open(write_file("空.txt", ""));
        QTRY_COMPARE(r.window->windowTitle(), application_title);
        QCOMPARE(title->text(), r.window->windowTitle());
    }

    void icons_follow_theme()
    {
        QStringList seen;
        for (const auto& theme : app_themes())
        {
            QSettings("TXTReader", "TXTReader").setValue("theme", theme.id);
            reader r;
            for (const theme_icon icon : {theme_icon::app, theme_icon::warning, theme_icon::clear})
            {
                const QImage image = load_theme_icon(icon).pixmap(64).toImage().convertToFormat(QImage::Format_ARGB32);
                QVERIFY2(!image.isNull(), qPrintable(theme.id));
                const QByteArray bytes(reinterpret_cast<const char*>(image.constBits()), image.sizeInBytes());
                const QString digest = QCryptographicHash::hash(bytes, QCryptographicHash::Sha1).toHex();
                QVERIFY2(!seen.contains(digest), qPrintable(theme.id));
                seen.append(digest);
            }
            QCOMPARE(QApplication::windowIcon().pixmap(64).toImage(), load_theme_icon(theme_icon::app).pixmap(64).toImage());
        }
    }

    void theme_icons_are_reused_after_switching_back()
    {
        reader r;
        const auto capture = [](QList<qint64>& keys)
        {
            QList<QImage> images;
            for (const theme_icon id : {theme_icon::app, theme_icon::warning, theme_icon::clear})
            {
                const QIcon icon = load_theme_icon(id);
                keys.append(icon.cacheKey());
                for (const qreal ratio : {1.0, 1.5, 2.0, 3.0})
                {
                    images.append(icon.pixmap(QSize(16, 16), ratio).toImage());
                }
            }
            return images;
        };
        QList<QList<qint64>> keys(app_themes().size());
        QList<QList<QImage>> images;
        for (auto& theme_keys : keys)
        {
            images.append(capture(theme_keys));
            QCOMPARE(images.last()[2].size(), QSize(32, 32));
            QCOMPARE(images.count(images.last()), 1);
            r.click_action("切换主题");
        }
        for (int i = 0; i < keys.size(); ++i)
        {
            QList<qint64> again;
            QCOMPARE(capture(again), images[i]);
            QCOMPARE(again, keys[i]);
            QCOMPARE(QApplication::windowIcon().cacheKey(), again.first());
            r.click_action("切换主题");
        }
    }

    void toolbar_icons_reuse_colors_without_mixing_states()
    {
        const auto icon = load_toolbar_icon("scroll", "stop", Qt::black);
        const auto plain = load_toolbar_icon("scroll", {}, Qt::black);
        const auto light = load_toolbar_icon("scroll", "stop", Qt::white);
        QVERIFY(!icon.isNull());
        for (const qreal ratio : {1.0, 1.5, 2.0, 3.0, 4.0, 5.0, 6.0, 1.0})
        {
            const QSize size(24, 18);
            const auto normal = icon.pixmap(size, ratio, QIcon::Normal, QIcon::Off);
            const auto checked = icon.pixmap(size, ratio, QIcon::Normal, QIcon::On);
            QCOMPARE(normal.size(), QSize(18, 18) * ratio);
            QCOMPARE(normal.devicePixelRatio(), ratio);
            QCOMPARE(normal.toImage(), plain.pixmap(size, ratio, QIcon::Normal, QIcon::On).toImage());
            QVERIFY(normal.toImage() != checked.toImage());
            QVERIFY(normal.toImage() != light.pixmap(size, ratio).toImage());
        }
        QCOMPARE(load_toolbar_icon("scroll", "stop", Qt::black).cacheKey(), icon.cacheKey());
    }

    void escape_restores_submitted_search()
    {
        reader r;
        r.open_and_wait(write_book("draft.txt", 3, 20, "暗号%1"));
        r.search("暗号");
        r.click_action("搜索");
        r.search_input->setText("别的词");
        QTest::keyClick(r.search_input, Qt::Key_Escape);
        QCOMPARE(r.search_input->text(), QString("暗号"));
        r.click_action("下一个");
        QCOMPARE(sidebar_list(r, "searchResultList")->currentIndex().row(), 1);
    }

    void submitting_the_same_query_advances_without_reset()
    {
        reader r;
        r.open_and_wait(write_book("repeat.txt", 3, 20, "暗号%1"));
        r.search("暗号");
        auto* results = sidebar_list(r, "searchResultList");
        QTRY_COMPARE(results->model()->rowCount(), 3);
        const QPersistentModelIndex first(results->currentIndex());
        r.search("暗号");
        QCOMPARE(results->currentIndex().row(), 1);
        QVERIFY(first.isValid());
    }

    void replacing_search_disables_old_navigation_immediately()
    {
        reader r;
        r.open_and_wait(write_book("replace.txt", 3, 20, "暗号%1"));
        r.search("暗号");
        auto* results = sidebar_list(r, "searchResultList");
        QTRY_COMPARE(results->model()->rowCount(), 3);
        emit r.window->search_triggered("暗号3");
        QVERIFY(!r.find_action("下一个")->isEnabled());
        QVERIFY(!r.find_action("上一个")->isEnabled());
        QCOMPARE(results->model()->rowCount(), 0);
        QTRY_COMPARE(results->model()->rowCount(), 1);
        QVERIFY(r.find_action("下一个")->isEnabled());
    }

    void clear_button_empties_search()
    {
        reader r;
        r.open_and_wait(write_file("clear.txt", "第1章 甲\n竹林\n"));
        QVERIFY(!r.search_input->actions().first()->isVisible());
        r.search("竹林");
        QVERIFY(r.search_input->actions().first()->isVisible());
        auto* chapter = r.window->findChild<QLabel*>("statusChapter");
        QTRY_COMPARE(chapter->text(), QString("找到 1 个结果"));
        r.search_input->actions().first()->trigger();
        QCOMPARE(chapter->text(), QString("第1章 甲"));
        QVERIFY(r.search_input->text().isEmpty());
        QVERIFY(!r.search_input->actions().first()->isVisible());
    }

    void every_theme_reaches_dialogs()
    {
        for (const auto& theme : app_themes())
        {
            QSettings("TXTReader", "TXTReader").setValue("theme", theme.id);
            reader r;
            const std::array<std::function<void()>, 3> dialogs = {
                [&r] { show_warning(r.window, "提示", "内容"); },
                [&r] { prompt_text(r.window, "提示", "内容", "abc"); },
                [&r] { choose_font(r.window, "提示", QFont()); },
            };
            for (const auto& open_dialog : dialogs)
            {
                bool checked = false;
                QTimer::singleShot(50,
                                   [&]
                                   {
                                       auto* dialog = QApplication::activeModalWidget();
                                       auto* bar = dialog->findChild<QWidget*>("titleBar");
                                       checked = bar != nullptr && bar->isVisible() && dialog->windowFlags().testFlag(Qt::FramelessWindowHint) &&
                                                 dialog->palette().color(QPalette::Window) == theme.window &&
                                                 dialog->layout()->menuBar() == bar && bar->width() == dialog->contentsRect().width() &&
                                                 bar->findChild<QLabel*>("windowTitle")->text() == "提示";
                                       bar->findChild<QToolButton*>("windowClose")->click();
                                   });
                open_dialog();
                QVERIFY2(checked, qPrintable(theme.id));
            }
        }
    }

    void step_buttons_change_layout_and_are_remembered()
    {
        const auto style = [] { return settings_manager().get_reading_style(); };
        const reading_style before = style();
        {
            reader r;
            for (const char* name : {"字体+", "行距+", "字距+"})
            {
                r.click_action(name);
            }
        }
        QCOMPARE(style().font.pointSizeF(), before.font.pointSizeF() + 2.0);
        QCOMPARE(style().line_spacing, before.line_spacing + 0.1);
        QCOMPARE(style().letter_spacing, before.letter_spacing + 0.5);
        reader r;
        for (const char* name : {"字体-", "行距-", "字距-"})
        {
            r.click_action(name);
        }
        QCOMPARE(style().font.pointSizeF(), before.font.pointSizeF());
        QCOMPARE(style().line_spacing, before.line_spacing);
        QCOMPARE(style().letter_spacing, before.letter_spacing);
    }

    void vim_keys_scroll_by_line_and_page()
    {
        reader r;
        r.open_and_wait(write_book("motions.txt", 5, 100));
        r.window->activateWindow();
        const auto* bar = r.view->verticalScrollBar();
        const int page = r.view->viewport()->height();
        const auto distance = [&](Qt::Key key, Qt::KeyboardModifiers modifiers)
        {
            const int before = bar->value();
            QTest::keyClick(r.window, key, modifiers);
            return bar->value() - before;
        };
        const int line = distance(Qt::Key_J, Qt::NoModifier);
        QVERIFY(line > 0 && line < page / 2);
        QCOMPARE(distance(Qt::Key_K, Qt::NoModifier), -line);
        QCOMPARE(distance(Qt::Key_F, Qt::ControlModifier), page);
        QCOMPARE(distance(Qt::Key_B, Qt::ControlModifier), -page);
        QCOMPARE(distance(Qt::Key_D, Qt::ControlModifier), qRound(page / 2.0));
        QCOMPARE(distance(Qt::Key_U, Qt::ControlModifier), -qRound(page / 2.0));

        r.list->setFocus();    // 点过目录后焦点在列表上
        const int before = bar->value();
        QTest::keyClick(r.list, Qt::Key_J);
        QCOMPARE(bar->value() - before, line);
        QCOMPARE(r.list->currentIndex().row(), 0);
    }

    void vim_keys_jump_between_chapters_and_book_ends()
    {
        reader r;
        r.open_and_wait(write_book("jumps.txt", 50, 60));
        r.window->activateWindow();
        const auto chapter = [&r] { return r.window->reading_position().chapter_index; };
        const auto twice = [&r](Qt::Key key)
        {
            QTest::keyClick(r.window, key);
            QTest::keyClick(r.window, key);
        };
        twice(Qt::Key_BracketRight);
        QTRY_COMPARE(chapter(), 1);
        twice(Qt::Key_BracketLeft);
        QTRY_COMPARE(chapter(), 0);

        QTest::keyClick(r.window, Qt::Key_G, Qt::ShiftModifier);
        QTRY_COMPARE(chapter(), 49);
        r.settle();
        QCOMPARE(r.view->verticalScrollBar()->value(), r.view->verticalScrollBar()->maximum());

        twice(Qt::Key_G);
        QTRY_COMPARE(chapter(), 0);
        QTRY_COMPARE(r.view->verticalScrollBar()->value(), 0);
        QTest::keyClick(r.window, Qt::Key_J);
        twice(Qt::Key_G);
        QTRY_COMPARE(r.view->verticalScrollBar()->value(), 0);
    }

    void scrolling_up_from_chapter_top_continues_into_previous_chapter()
    {
        reader r;
        r.open_and_wait(write_book("upward.txt", 20, 60));
        r.window->activateWindow();
        emit r.window->chapter_selected(10);
        r.settle();
        QCOMPARE(r.window->reading_position().chapter_index, 10);
        QTest::keyClick(r.window, Qt::Key_B, Qt::ControlModifier);
        QTRY_COMPARE(r.window->reading_position().chapter_index, 9);
    }

    void vim_keys_search_and_type_normally_in_search_box()
    {
        reader r;
        r.open_and_wait(write_file("keys.txt", "第1章 甲\njk one\n第2章 乙\njk two\n第3章 丙\njk three\n"));
        r.window->activateWindow();
        const auto count = [&r] { return r.window->findChild<QLabel*>("statusSearch")->text(); };
        QTest::keyClick(r.window, Qt::Key_Slash);
        QTRY_VERIFY(r.search_input->hasFocus());
        QTest::keyClicks(r.search_input, "jk");
        QCOMPARE(r.search_input->text(), QString("jk"));
        QTest::keyClick(r.search_input, Qt::Key_Return);
        QVERIFY(!r.search_input->hasFocus());
        QTRY_COMPARE(count(), QString("1 / 3"));
        QTest::keyClick(r.window, Qt::Key_N);
        QCOMPARE(count(), QString("2 / 3"));
        QTest::keyClick(r.window, Qt::Key_N, Qt::ShiftModifier);
        QCOMPARE(count(), QString("1 / 3"));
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

    void empty_reader_opens_a_recent_file()
    {
        const QString path = write_book("recent.txt", 3, 5);
        {
            reader r;
            QVERIFY(r.list->isVisible());
            QVERIFY(r.view->isVisible());
            QVERIFY(!r.search_input->isEnabled());
            r.open_and_wait(path);
            QVERIFY(r.search_input->isEnabled());
        }
        reader r;
        auto* recent = r.find_action("最近")->menu();
        recent->aboutToShow();
        QCOMPARE(recent->actions().first()->text(), QString("recent.txt"));
        recent->actions().first()->trigger();
        QTRY_COMPARE(r.list->model()->rowCount(), 3);
    }

    void recent_menu_tracks_changes_from_another_reader()
    {
        reader r;
        auto* menu = r.find_action("最近")->menu();
        settings_manager other;
        other.record_book_opened(write_book("original.txt", 2, 5), "original", 0);
        menu->aboutToShow();
        menu->aboutToShow();
        QCOMPARE(menu->actions().first()->text(), QString("original.txt"));
        other.record_book_opened(write_book("new.txt", 3, 5), "new", 0);
        menu->aboutToShow();
        QCOMPARE(menu->actions().first()->text(), QString("new.txt"));
        other.clear_recent_files();
        menu->aboutToShow();
        QVERIFY(!menu->actions().first()->isEnabled());
    }

    void misread_file_name_is_repaired_for_display_only()
    {
        const QString path = write_book(QString::fromLatin1("\xA1\xB6\xC8\xE5\xB5\xC0\xD6\xC1\xCA\xA5\xA1\xB7.txt"), 3, 5);
        {
            reader r;
            r.open_and_wait(path);
            QCOMPARE(r.window->windowTitle(), QString("《儒道至圣》"));
            QStringList menu_texts;
            for (QMenu* menu : r.window->findChildren<QMenu*>())
            {
                emit menu->aboutToShow();
                for (const QAction* action : menu->actions())
                {
                    menu_texts.append(action->text());
                }
            }
            QVERIFY(menu_texts.contains("《儒道至圣》.txt"));
        }
        reader r;
        auto* recent = r.find_action("最近")->menu();
        recent->aboutToShow();
        QCOMPARE(recent->actions().first()->text(), QString("《儒道至圣》.txt"));
        QCOMPARE(recent->actions().first()->toolTip(), path);
        recent->actions().first()->trigger();
        QTRY_COMPARE(r.list->model()->rowCount(), 3);
    }

    void names_are_not_interpreted_as_markup()
    {
        const QString path = write_file("A&B <b>x<i>.txt", "第一章 <b>重</b>生\n正文\n第二章 归来\n正文\n");
        reader r;
        r.open_and_wait(path);
        QCOMPARE(r.window->windowTitle(), QString("A&B <b>x<i>"));
        QVERIFY(r.list->model()->index(0, 0).data(Qt::ToolTipRole).toString().contains("&lt;b&gt;"));
        QCOMPARE(r.list->model()->index(1, 0).data(Qt::ToolTipRole).toString(), QString("第二章 归来"));
        QStringList menu_texts;
        for (QMenu* menu : r.window->findChildren<QMenu*>())
        {
            emit menu->aboutToShow();
            for (const QAction* action : menu->actions())
            {
                menu_texts.append(action->text());
            }
        }
        QVERIFY(menu_texts.contains("A&&B <b>x<i>.txt"));
    }

    static QAbstractItemView* sidebar_list(const reader& r, const char* name) { return r.window->findChild<QAbstractItemView*>(name); }

    static void click_row(QAbstractItemView* list, int row)
    {
        const QModelIndex index = list->model()->index(row, 0);
        list->scrollTo(index);
        QTest::mouseClick(list->viewport(), Qt::LeftButton, {}, list->visualRect(index).center());
    }

    void bookmark_can_be_added_visited_and_removed()
    {
        const QString path = write_book("bookmark.txt", 40, 60);
        txtreader::parser::ChapterPosition marked;
        {
            reader r;
            r.open_and_wait(path);
            r.window->activateWindow();
            auto* bookmarks = sidebar_list(r, "bookmarkList");
            emit r.window->chapter_selected(20);
            r.settle();
            r.view->scroll_by_lines(7);
            marked = r.window->reading_position();
            QTest::keyClick(r.window, Qt::Key_M);
            QCOMPARE(bookmarks->model()->rowCount(), 1);
            QVERIFY(bookmarks->model()->index(0, 0).data().toString().startsWith("第21章 标题21\n"));
            emit r.window->chapter_selected(5);
            r.settle();
            QTest::keyClick(r.window, Qt::Key_M);
            QCOMPARE(bookmarks->model()->rowCount(), 2);
            QVERIFY(bookmarks->model()->index(0, 0).data().toString().startsWith("第6章"));    // 按书中顺序
            QTest::keyClick(r.window, Qt::Key_M);                                                // 同一位置再按一次是删除
            QCOMPARE(bookmarks->model()->rowCount(), 1);
        }
        const QString renamed = dir_.filePath("bookmark-renamed.txt");
        QVERIFY(QFile::rename(path, renamed));
        {
            reader r;
            r.open_and_wait(renamed);
            r.window->activateWindow();
            auto* bookmarks = sidebar_list(r, "bookmarkList");
            QCOMPARE(bookmarks->model()->rowCount(), 1);
            emit r.window->book_start_triggered();
            r.settle();
            QVERIFY(!bookmarks->isVisible());
            QTest::keyClick(r.window, Qt::Key_Apostrophe);
            QVERIFY(bookmarks->isVisible());
            click_row(bookmarks, 0);
            QTRY_COMPARE(r.window->reading_position(), marked);
            bookmarks->setFocus();
            QTest::keyClick(bookmarks, Qt::Key_Delete);
            QCOMPARE(bookmarks->model()->rowCount(), 0);
        }
        reader r;
        r.open_and_wait(renamed);
        QCOMPARE(sidebar_list(r, "bookmarkList")->model()->rowCount(), 0);
    }

    // 在正文的 point 处点右键，返回菜单文字，并点击其中一项。
    static QStringList use_reading_menu(const reader& r, const QPoint& point, const QString& choice)
    {
        QStringList texts;
        QTimer::singleShot(0,
                           [&]
                           {
                               auto* menu = qobject_cast<QMenu*>(QApplication::activePopupWidget());
                               QVERIFY(menu != nullptr);
                               QAction* chosen = nullptr;
                               for (QAction* action : menu->actions())
                               {
                                   texts.append(action->text());
                                   chosen = action->text() == choice ? action : chosen;
                               }
                               menu->close();
                               if (chosen != nullptr)
                               {
                                   chosen->trigger();
                               }
                           });
        QContextMenuEvent event(QContextMenuEvent::Mouse, point, r.view->viewport()->mapToGlobal(point));
        QApplication::sendEvent(r.view->viewport(), &event);
        return texts;
    }

    void context_menu_bookmarks_clicked_line()
    {
        reader r;
        r.open_and_wait(write_book("menu.txt", 10, 60));
        r.view->scroll_by_lines(4);
        auto* bookmarks = sidebar_list(r, "bookmarkList");
        const QPoint middle(200, r.view->viewport()->height() / 2);
        const auto top = r.window->reading_position();
        QVERIFY(use_reading_menu(r, middle, "添加书签").contains("复制"));
        QCOMPARE(bookmarks->model()->rowCount(), 1);
        QCOMPARE(r.window->reading_position(), top);    // 不滚动
        emit r.window->bookmark_selected(0);
        r.settle();
        QVERIFY(r.window->reading_position().offset > top.offset);    // 是点击的那一行，不是屏幕顶部

        emit r.window->book_start_triggered();
        r.settle();
        r.view->scroll_by_lines(4);
        r.click_action("字体-");    // 重新折行后仍能认出
        emit r.window->bookmark_selected(0);
        r.settle();
        QVERIFY(use_reading_menu(r, QPoint(200, 5), "删除书签").contains("删除书签"));
        QCOMPARE(bookmarks->model()->rowCount(), 0);
        QVERIFY(!bookmarks->isVisible());
        use_reading_menu(r, middle, "书签列表");
        QVERIFY(bookmarks->isVisible());
    }

    void bookmarks_survive_appended_chapters_and_stay_with_their_book()
    {
        const QString path = write_book("bookmark-serial.txt", 10, 60);
        reader r;
        r.open_and_wait(path);
        r.window->activateWindow();
        QTest::keyClick(r.window, Qt::Key_M);
        auto* bookmarks = sidebar_list(r, "bookmarkList");
        QCOMPARE(bookmarks->model()->rowCount(), 1);
        r.open_and_wait(write_book("bookmark-other.txt", 12, 60));
        QCOMPARE(bookmarks->model()->rowCount(), 0);
        r.open_and_wait(write_book("bookmark-serial.txt", 15, 60));
        QCOMPARE(bookmarks->model()->rowCount(), 1);
    }

    void bookmark_past_the_end_of_a_shortened_book_is_not_listed()
    {
        reader r;
        r.open_and_wait(write_book("shortened.txt", 10, 60));
        emit r.window->book_end_triggered();
        r.settle();
        emit r.window->bookmark_toggled(r.view->top_line());
        auto* bookmarks = sidebar_list(r, "bookmarkList");
        QCOMPARE(bookmarks->model()->rowCount(), 1);
        r.open_and_wait(write_book("shortened.txt", 5, 60));
        QCOMPARE(bookmarks->model()->rowCount(), 0);
    }

    void undo_restores_only_the_last_bookmark_in_the_same_book()
    {
        const QString path = write_book("undo.txt", 6, 60);
        reader r;
        r.open_and_wait(path);
        r.window->activateWindow();
        auto* list = sidebar_list(r, "bookmarkList");
        QTest::keyClick(r.window, Qt::Key_M);
        r.view->scroll_by_lines(8);
        QTest::keyClick(r.window, Qt::Key_M);
        const auto first = list->model()->index(0, 0).data();
        QTest::keyClick(r.window, Qt::Key_Apostrophe);
        list->setCurrentIndex(list->model()->index(0, 0));
        list->setFocus();
        QTest::keyClick(list, Qt::Key_Delete);
        QCOMPARE(list->model()->rowCount(), 1);

        r.click_action("搜索");
        r.search_input->setFocus();
        QTest::keyClicks(r.search_input, "abc");
        QTest::keyClick(r.search_input, Qt::Key_Z, Qt::ControlModifier);
        QVERIFY(r.search_input->text().isEmpty());
        QTest::keyClick(r.search_input, Qt::Key_Z, Qt::ControlModifier);
        QCOMPARE(list->model()->rowCount(), 1);

        list->setFocus();
        const auto position = r.window->reading_position();
        QTest::keyClick(list, Qt::Key_Z, Qt::ControlModifier);
        QTest::keyClick(list, Qt::Key_Z, Qt::ControlModifier);
        QCOMPARE(list->model()->rowCount(), 2);
        QCOMPARE(list->model()->index(0, 0).data(), first);
        QCOMPARE(r.window->reading_position(), position);
        emit r.window->bookmark_removal_requested(0);
        r.open_and_wait(write_book("undo-other.txt", 3, 60));
        QTest::keyClick(r.window, Qt::Key_Z, Qt::ControlModifier);
        QCOMPARE(list->model()->rowCount(), 0);
    }

    void typing_in_search_box_does_not_add_bookmark()
    {
        reader r;
        r.open_and_wait(write_book("bookmark-type.txt", 3, 60));
        r.window->activateWindow();
        r.click_action("搜索");
        r.search_input->setFocus();
        QTest::keyClicks(r.search_input, "m'");
        QCOMPARE(r.search_input->text(), QString("m'"));
        QCOMPARE(sidebar_list(r, "bookmarkList")->model()->rowCount(), 0);
    }

    void full_search_preserves_non_overlapping_matches_across_chapters()
    {
        reader r;
        const auto lines = QByteArray("aaaaaAAAAA\n").repeated(30000);
        r.open_and_wait(write_file("many-matches.txt", QByteArray("第1章 甲\n") + lines + "第2章 结尾\naaa\n"));
        auto* results = sidebar_list(r, "searchResultList");
        auto* status = r.window->findChild<QLabel*>("statusSearch");
        emit r.window->search_triggered("aaa");
        QTRY_COMPARE(status->text(), QString("1 / 30001"));
        QCOMPARE(results->model()->rowCount(), 30001);
        r.click_action("上一个");
        QCOMPARE(results->currentIndex().row(), 30000);
        QVERIFY(results->currentIndex().data(Qt::ToolTipRole).toString().contains("第2章"));
        QTRY_VERIFY(r.view->is_chapter_displayed(1));
        r.click_action("下一个");
        QCOMPARE(results->currentIndex().row(), 0);
        QTRY_VERIFY(r.view->is_chapter_displayed(0));
    }

    void search_navigation_waits_for_the_remaining_matches()
    {
        reader r;
        const QByteArray gap = QByteArray("正文正文正文正文\n").repeated(20000);
        r.open_and_wait(write_file("sparse.txt", QByteArray("第1章 甲\n暗号\n") + gap + "第2章 乙\n暗号\n暗号\n"));
        auto* results = sidebar_list(r, "searchResultList");
        for (const int direction : {1, -1})
        {
            bool pressed = false;
            const auto connection = connect(results->selectionModel(), &QItemSelectionModel::currentChanged, this, [&](const QModelIndex& index)
            {
                if (!pressed && index.row() == 0 && results->model()->rowCount() == 1)
                {
                    pressed = true;
                    r.click_action(direction > 0 ? "下一个" : "上一个");
                }
            });
            emit r.window->search_triggered("暗号");
            QTRY_COMPARE(results->model()->rowCount(), 3);
            disconnect(connection);
            QVERIFY(pressed);
            QCOMPARE(results->currentIndex().row(), direction > 0 ? 1 : 2);
            emit r.window->search_triggered("");
        }
    }

    void replacing_or_clearing_search_discards_pending_results()
    {
        reader r;
        r.open_and_wait(write_book("change-search.txt", 300, 40, "暗号%1"));
        auto* results = sidebar_list(r, "searchResultList");
        emit r.window->search_triggered("的");
        emit r.window->search_triggered("暗号300");
        QTRY_COMPARE(results->model()->rowCount(), 1);
        QCOMPARE(results->currentIndex().data().toString(), QString("暗号300"));
        QTRY_VERIFY(r.view->is_chapter_displayed(299));

        emit r.window->search_triggered("竹林");
        emit r.window->search_triggered("");
        QVERIFY(!r.window->findChild<QLabel*>("statusChapter")->text().contains("正在搜索"));
        emit r.window->chapter_selected(0);
        QTRY_VERIFY(r.view->is_chapter_displayed(0));
        QCOMPARE(results->model()->rowCount(), 0);
        QVERIFY(!r.find_action("下一个")->isEnabled());

        emit r.window->search_triggered("的");
        r.open_and_wait(write_book("new-search.txt", 3, 20));
        QCOMPARE(results->model()->rowCount(), 0);
        QVERIFY(!r.find_action("上一个")->isEnabled());
    }

    void search_offsets_survive_large_gaps_and_preserve_the_first_batch()
    {
        QList<int> expected;
        for (int i = 0; i < 5000; ++i)
        {
            expected.append(i);
        }
        expected.append({65535, 65536, 65537, 131071, 131072, 400000, 400001});
        QByteArray text(expected.last() + 1, 'a');
        for (int offset : expected)
        {
            text[offset] = 'b';
        }
        novel_manager manager;
        manager.load_file(1, write_file("offsets.txt", text), txtreader::parser::default_chapter_regex(), {});
        search_offsets first;
        search_offsets all;
        connect(&manager, &novel_manager::search_results_ready, this,
                [&](quint64, const QString&, const search_offsets& matches, bool complete)
                {
                    (complete ? all : first) = matches;
                });
        manager.search(2, "b");
        QTRY_COMPARE(all.size(), expected.size());
        QVERIFY(!first.isEmpty());
        QVERIFY(first.size() < all.size());
        for (int i = all.size() - 1; i >= 0; --i)
        {
            QCOMPARE(all[i], expected[i]);
            if (i < first.size())
            {
                QCOMPARE(first[i], expected[i]);
            }
        }
    }

    void search_matches_plain_scan_across_blocks_and_chunks()
    {
        // 少量字反复组合，命中密集、首尾相同而中间不同，并跨越 64 字小段和 131072 字分块。
        const QStringList pieces{"的", "的", "山", "水", "的山的", "𠮷", "a"};
        QRandomGenerator random(7);
        QString source;
        while (source.size() < 300000)
        {
            source += pieces[random.bounded(static_cast<int>(pieces.size()))];
        }
        // 长串重复字中只有一处不同，长词的首尾处处吻合，只能靠中间部分区分。
        source += QString(1000, QChar(u'的')) + "山" + QString(1000, QChar(u'的')) + "终点";
        // 重复字跨过第 3 个分块边界后才出现不同的字，长词核对到一半须留到下一轮；末段的周期文字须退回较短的前缀续接。
        source = source.leftJustified(3 * 131072 + 4000, QChar(u'的')) + "山" + QString(9000, QChar(u'的'));
        source += QString("的山").repeated(500) + "的的山" + "终点";

        // 重叠的双字词在段首、段尾和分块交界处都必须从左到右配对。
        source = source.leftJustified(4 * 131072 - 1, QChar(u'水')) + "人人人人人";
        for (int length = 1; length <= 130; ++length)
        {
            source += QString(length, QChar(u'人')) + "山";
        }

        novel_manager manager;
        QString text;
        connect(&manager, &novel_manager::file_loaded, this, [&](quint64, const novel_load_result& result) { text = result.document->text; });
        manager.load_file(1, write_file("scan.txt", source.toUtf8()), txtreader::parser::default_chapter_regex(), {});
        QVERIFY(text.contains(source));

        QStringList keywords{"的", "山", "的山", "的的", "人人", "的山的", "的山的山的", "𠮷", "点", "终点", "终点了", "龘", text, text + "的"};
        for (const int offset : {0, 63, 64, 131070, 131071, 131072, 262143})
        {
            for (const int length : {1, 2, 3, 63, 64, 65, 200})
            {
                keywords.append(text.mid(offset, length));
            }
        }

        const QString periodic = QString("的山").repeated(100);
        keywords << periodic << periodic + "的的山" << periodic + "的的水" << text.mid(131072 - 4000, 8001) << text.mid(131072 - 8000, 8001);
        for (const int length : {65, 801, 8001})
        {
            const QString repeated(length, QChar(u'的'));
            keywords.append(repeated);
            for (const int different : {1, length / 2, length - 2})
            {
                keywords.append(QString(repeated).replace(different, 1, "山"));
                keywords.append(QString(repeated).replace(different, 1, "水"));
            }
        }

        search_offsets all;
        quint64 completed = 0;
        connect(&manager,
                &novel_manager::search_results_ready,
                this,
                [&](quint64 id, const QString&, const search_offsets& matches, bool complete)
                {
                    all = matches;
                    completed = complete ? id : 0;
                });
        quint64 id = 1;
        for (const auto& keyword : keywords)
        {
            manager.search(++id, keyword);
            QTRY_COMPARE(completed, id);
            QList<int> expected;
            for (qsizetype match = 0; (match = text.indexOf(keyword, match)) >= 0; match += keyword.size())
            {
                expected.append(static_cast<int>(match));
            }
            QList<int> actual;
            for (int row = 0; row < all.size(); ++row)
            {
                actual.append(all[row]);
            }
            QVERIFY2(actual == expected, qPrintable(keyword.left(80)));
        }
    }

    void search_masks_preserve_order_across_page_and_offset_limits()
    {
        search_offsets offsets;
        QList<int> expected;
        const auto add = [&](int begin, quint64 mask)
        {
            offsets.append_mask(begin, mask);
            for (int i = 0; i < 64; ++i)
            {
                if (mask & (quint64(1) << i))
                {
                    expected.append(begin + i);
                }
            }
        };
        add(0, 1);
        const search_offsets snapshot = offsets;
        add(64, 0x800000000000001fULL);
        add(65536 - 64, 0x8000000000000001ULL);
        add(65536, 0x81);
        for (int i = 1; i <= 100; ++i)
        {
            add(65536 + 64 * i, (quint64(1) << (i % 9)) - 1);
        }
        add(200000, ~quint64(0));
        add(200064, 3);
        QCOMPARE(snapshot.size(), 1);
        QCOMPARE(snapshot[0], 0);
        QCOMPARE(offsets.size(), expected.size());
        for (int i = 0; i < offsets.size(); ++i)
        {
            QCOMPARE(offsets[i], expected[i]);
        }
    }

    void search_offsets_locate_rows_in_dense_and_sparse_pages()
    {
        // 前半每页都落在同一区间内，后半每页横跨许多区间，命中正好在区间首尾。
        QList<int> expected;
        search_offsets offsets;
        const auto append = [&](int offset)
        {
            expected.append(offset);
            offsets.append(offset);
        };
        for (int i = 0; i < 200000; ++i)
        {
            append(i);
        }
        const search_offsets snapshot = offsets;
        for (int i = 4; i < 3000; ++i)
        {
            append((i << 16) - 1);
            append(i << 16);
        }
        append(std::numeric_limits<int>::max());

        QCOMPARE(offsets.size(), expected.size());
        QCOMPARE(snapshot.size(), 200000);
        for (int i = expected.size() - 1; i >= 0; --i)
        {
            if (offsets[i] != expected[i] || (i < snapshot.size() && snapshot[i] != expected[i]))
            {
                QFAIL(qPrintable(QStringLiteral("row %1").arg(i)));
            }
        }
    }

    void queued_searches_skip_replaced_keywords_and_old_books()
    {
        novel_manager manager;
        const auto regex = txtreader::parser::default_chapter_regex();
        manager.load_file(1, write_file("search-before.txt", "竹林和山林"), regex, {});
        QList<quint64> replies;
        connect(&manager, &novel_manager::search_results_ready, this,
                [&](quint64 id, const QString&, const search_offsets& hits, bool complete)
                {
                    replies.append(id);
                    QVERIFY(complete);
                    QCOMPARE(hits.size(), 1);
                    QCOMPARE(hits[0], 2);
                });
        manager.search(2, "林");
        manager.search(3, {});
        QCoreApplication::sendPostedEvents(&manager, QEvent::MetaCall);
        QVERIFY(replies.isEmpty());
        manager.search(4, "竹林");
        manager.load_file(5, write_file("search-after.txt", "山间竹林"), regex, {});
        QCoreApplication::sendPostedEvents(&manager, QEvent::MetaCall);
        QVERIFY(replies.isEmpty());
        manager.search(6, "山");
        manager.search(7, "竹林");
        QTRY_COMPARE(replies, QList<quint64>{7});
    }

    void search_yields_to_chapter_requests_and_stops_when_replaced()
    {
        novel_manager manager;
        const auto path = write_file("yield-search.txt", QByteArray("第1章 开头\n") + QByteArray(1024 * 1024, 'a') + "\n第2章 结尾\n终点\n");
        document_ptr book;
        connect(&manager, &novel_manager::file_loaded, this, [&](quint64, const novel_load_result& result) { book = result.document; });
        manager.load_file(1, path, txtreader::parser::default_chapter_regex(), {});

        bool first_batch = false;
        bool chapter_ready = false;
        bool replacement_ready = false;
        connect(&manager,
                &novel_manager::search_results_ready,
                this,
                [&](quint64 id, const QString&, const search_offsets& offsets, bool complete)
                {
                    if (id == 2)
                    {
                        QVERIFY(!complete);
                        first_batch = !offsets.isEmpty() && offsets.size() < 1024 * 1024;
                    }
                    if (id == 4 && complete)
                    {
                        QCOMPARE(offsets.size(), 1);
                        replacement_ready = true;
                    }
                });

        manager.search(2, "a");
        QMetaObject::invokeMethod(
            &manager,
            [&]
            {
                chapter_ready = book->chapter(1).view().contains(u"终点");
                manager.search(4, "终点");
            },
            Qt::QueuedConnection);
        QTRY_VERIFY(replacement_ready);
        QVERIFY(first_batch);
        QVERIFY(chapter_ready);
    }

    void extended_search_results_support_keyboard_clicks_and_replacement()
    {
        reader r;
        const auto lines = QByteArray("暗号 甲乙丙丁\n").repeated(30000);
        r.open_and_wait(write_file("search-list.txt", QByteArray("第1章 甲\n") + lines + "第2章 乙\n暗号 终点\n"));
        auto* results = sidebar_list(r, "searchResultList");
        emit r.window->search_triggered("暗号");
        QTRY_COMPARE(results->model()->rowCount(), 30001);
        QTest::keyClick(results, Qt::Key_End);
        const auto last = results->model()->index(30000, 0);
        QCOMPARE(results->currentIndex(), last);
        QCOMPARE(results->indexAt(results->visualRect(last).center()), last);
        QVERIFY(last.data(Qt::ToolTipRole).toString().contains("第2章"));
        QTest::keyClick(results, Qt::Key_Up);
        QCOMPARE(results->currentIndex().row(), 29999);
        QTest::keyClick(results, Qt::Key_PageUp);
        QVERIFY(results->currentIndex().row() < 29999);
        QTest::keyClick(results, Qt::Key_Home);
        QCOMPARE(results->currentIndex().row(), 0);
        const auto middle = results->model()->index(15000, 0);
        results->scrollTo(middle, QAbstractItemView::PositionAtCenter);
        QCOMPARE(results->indexAt(results->viewport()->rect().center()), middle);
        click_row(results, 30000);
        QTRY_VERIFY(r.view->is_chapter_displayed(1));
        QCOMPARE(r.window->findChild<QLabel*>("statusSearch")->text(), QString("30001 / 30001"));
        emit r.window->search_triggered("终点");
        QTRY_COMPARE(results->model()->rowCount(), 1);
        QTRY_COMPARE(results->verticalScrollBar()->maximum(), 0);
        QCOMPARE(results->indexAt({4, 4}).row(), 0);
    }

    void search_results_are_listed_and_clickable()
    {
        reader r;
        r.open_and_wait(write_book("results.txt", 40, 30, "暗号%1在此"));
        auto* results = sidebar_list(r, "searchResultList");
        QVERIFY(!results->isVisible());
        r.search("暗号");
        QVERIFY(results->isVisible());
        QCOMPARE(results->model()->rowCount(), 40);
        QCOMPARE(results->currentIndex().row(), 0);
        QCOMPARE(results->model()->index(24, 0).data().toString(), QString("暗号25在此"));
        QVERIFY(results->model()->index(24, 0).data(Qt::ToolTipRole).toString().contains("第25章"));

        click_row(results, 24);
        r.settle();
        QCOMPARE(r.window->findChild<QLabel*>("statusSearch")->text(), QString("25 / 40"));
        QVERIFY(r.view->is_chapter_displayed(24));
        r.click_action("下一个");
        r.settle();
        QCOMPARE(results->currentIndex().row(), 25);

        r.search_input->clear();
        QCOMPARE(results->model()->rowCount(), 0);
        QVERIFY(r.list->isVisible());    // 回到目录
    }

    void hidden_sidebar_stays_hidden_while_searching()
    {
        reader r;
        r.open_and_wait(write_book("hidden-sidebar.txt", 5, 30));
        r.click_action("目录");
        QVERIFY(!r.list->isVisible());
        r.search("竹林");
        QVERIFY(!sidebar_list(r, "searchResultList")->isVisible());
    }

    void failed_open_keeps_the_empty_reader_available()
    {
        reader r;
        r.open(write_file("empty.txt", {}));
        QTRY_VERIFY(r.window->findChild<QLabel*>("statusChapter")->text().contains("文件没有正文"));
        QVERIFY(r.list->isVisible());
        QVERIFY(!r.search_input->isEnabled());
        QVERIFY(r.find_action("打开")->isEnabled());
        r.open_and_wait(write_book("after-error.txt", 3, 5));
        QVERIFY(r.search_input->isEnabled());
    }

    void theme_and_background_change_independently()
    {
        const auto view_color = [](const reader& r)
        { return r.window->grab().toImage().pixelColor(r.view->viewport()->mapTo(r.window, QPoint(4, 4))); };
        const auto tool_bar_color = [](const reader& r)
        {
            const auto* tool_bar = r.window->findChild<QToolBar*>();
            return r.window->grab().toImage().pixelColor(tool_bar->mapTo(r.window, QPoint(1, 1)));
        };
        const auto& backgrounds = reading_backgrounds();
        const QString path = write_book("independent.txt", 3, 60);
        {
            reader r;
            r.open_and_wait(path);
            const QColor chrome = tool_bar_color(r);
            // 经典界面的工具栏和正文共用纸色
            for (const auto& background : backgrounds)
            {
                QCOMPARE(view_color(r), background.color);
                QCOMPARE(tool_bar_color(r), background.color);
                QCOMPARE(r.window->palette().color(QPalette::Window), background.color);
                r.click_action("切换背景");
            }
            QCOMPARE(view_color(r), backgrounds.first().color);
            r.click_action("切换背景");

            // 切换主题改变整个程序，每个主题使用自己的背景
            for (const auto& theme : app_themes())
            {
                if (theme.id != "light")
                {
                    QCOMPARE(r.window->palette().color(QPalette::Window), theme.window);
                    QVERIFY(tool_bar_color(r) != chrome);
                    QCOMPARE(view_color(r), find_reading_background(theme.default_background).color);
                }
                r.click_action("切换主题");
            }
            QCOMPARE(view_color(r), backgrounds[1].color);
            r.click_action("切换主题");
        }
        reader r;
        r.open_and_wait(path);
        QCOMPARE(r.window->palette().color(QPalette::Window), app_themes()[1].window);
        QCOMPARE(view_color(r), find_reading_background(app_themes()[1].default_background).color);
    }

    // QSettings 的落盘要等待磁盘，设置变化必须先完整上屏，不能留到落盘之后。
    void setting_changes_reach_the_screen_before_the_event_loop_continues()
    {
        if (QGuiApplication::platformName() != "offscreen")
        {
            QSKIP("需要 offscreen 平台读取已上屏的画面");
        }
        reader r;
        r.open_and_wait(write_book("immediate-paint.txt", 3, 60));
        const auto on_screen = [&] { return r.window->screen()->grabWindow(r.window->winId()).toImage(); };
        QStringList actions = {"字体+", "字体-", "行距+", "行距-", "字距+", "字距-"};
        actions += QStringList(reading_backgrounds().size(), "切换背景");
        actions += QStringList(app_themes().size(), "切换主题");
        for (const QString& action : std::as_const(actions))
        {
            r.settle();
            const QImage before = on_screen();
            QVERIFY(!before.isNull());
            r.click_action(action);
            const QImage first = on_screen();
            QVERIFY2(first != before, qPrintable(action));
            r.settle();
            QVERIFY2(on_screen() == first, qPrintable(action + settings_manager().get_theme_id()));
        }
    }

    void immediate_painting_leaves_other_and_hidden_windows_alone()
    {
        struct event_counter : QObject
        {
            QEvent::Type type;
            int count = 0;
            explicit event_counter(QEvent::Type counted) : type(counted) {}
            bool eventFilter(QObject* watched, QEvent* event) override
            {
                count += event->type() == type;
                return QObject::eventFilter(watched, event);
            }
        };
        reader r;
        r.open_and_wait(write_book("immediate-paint-scope.txt", 3, 60));
        QDialog other(r.window);
        other.show();
        r.settle();
        event_counter layouts(QEvent::LayoutRequest);
        other.installEventFilter(&layouts);
        QCoreApplication::postEvent(&other, new QEvent(QEvent::LayoutRequest));
        r.click_action("字体+");
        QCOMPARE(layouts.count, 0);
        other.hide();

        r.window->hide();
        r.settle();
        event_counter paints(QEvent::Paint);
        r.window->installEventFilter(&paints);
        const QImage before = r.view->grab().toImage();
        for (qsizetype i = 0; i < app_themes().size(); ++i)
        {
            r.click_action("切换主题");
        }
        QCOMPARE(paints.count, 0);
        QVERIFY(!r.window->isVisible());
        r.window->show();
        r.settle();
        QVERIFY(paints.count > 0);
        QCOMPARE(r.view->grab().toImage(), before);
    }

    void light_theme_starts_without_restyling_the_application()
    {
        struct style_change_counter : QObject
        {
            int count = 0;
            bool eventFilter(QObject* watched, QEvent* event) override
            {
                count += event->type() == QEvent::StyleChange ? 1 : 0;
                return QObject::eventFilter(watched, event);
            }
        };
        {
            const reader r;    // 清除其他用例留下的应用样式表
            QVERIFY(qApp->styleSheet().isEmpty());
        }

        // 阅读窗口之外的控件只会因应用样式变化收到 StyleChange
        style_change_counter changes;
        QWidget bystander;
        bystander.ensurePolished();
        bystander.installEventFilter(&changes);
        const reader r;
        QCOMPARE(changes.count, 0);
        QVERIFY(!r.window->styleSheet().isEmpty());

        for (const auto& theme : app_themes())
        {
            QCOMPARE(qApp->styleSheet().isEmpty(), theme.id == "light");
            QCOMPARE(r.window->styleSheet().isEmpty(), theme.id != "light");
            r.click_action("切换主题");
        }
        QVERIFY(qApp->styleSheet().isEmpty());
        QVERIFY(!r.window->styleSheet().isEmpty());
    }

    void classic_toolbar_and_directory_follow_dark_paper()
    {
        QSettings("TXTReader", "TXTReader").setValue("background/light", "charcoal");
        reader r;
        r.open_and_wait(write_book("dark-paper.txt", 4, 30));
        const auto* bar = r.window->findChild<QToolBar*>();
        const auto* open = bar->widgetForAction(r.find_action("打开"));
        const auto* title = r.window->findChild<QLabel*>("windowTitle");
        const auto* close = r.window->findChild<QToolButton*>("windowClose");
        QVERIFY(title && close);
        const auto check_ink = [&](bool dark)
        {
            QCOMPARE(title->palette().color(QPalette::WindowText).lightnessF() > 0.5, dark);
            QCOMPARE(close->palette().color(QPalette::ButtonText).lightnessF() > 0.5, dark);
            QCOMPARE(open->palette().color(QPalette::ButtonText).lightnessF() > 0.5, dark);
            QCOMPARE(r.list->palette().color(QPalette::Text).lightnessF() > 0.5, dark);
            QCOMPARE(r.search_input->palette().color(QPalette::Text).lightnessF() > 0.5, dark);
        };
        check_ink(true);
        r.click_action("切换背景");
        r.click_action("切换背景");
        check_ink(false);
        QTest::keyClick(r.window, Qt::Key_T, Qt::ControlModifier);
        QTRY_COMPARE(settings_manager().get_theme_id(), QString("dark"));
    }

    void dynamic_background_highlight_follows_the_theme()
    {
        reader r;
        r.open_and_wait(write_book("dynamic-toggle.txt", 3, 60));
        auto* bar = r.window->findChild<QToolBar*>();
        auto* toggle = qobject_cast<QToolButton*>(bar->widgetForAction(r.find_action("动态背景")));
        auto* theme = qobject_cast<QToolButton*>(bar->widgetForAction(r.find_action("切换主题")));
        QVERIFY(toggle && theme);
        QVERIFY(toggle->isCheckable());
        toggle->click();
        for (const auto& skin : app_themes())
        {
            reader::settle();
            QCOMPARE(settings_manager().get_theme_id(), skin.id);
            QVERIFY(toggle->isChecked());
            QCOMPARE(toggle->text(), QString("动态背景"));
            QVERIFY(!r.find_action("切换背景")->isEnabled());
            const auto before = theme->geometry();
            // 取同一高度的按钮内边距，排除工具栏渐变和正文纸色的干扰。
            const auto image = bar->grab().toImage();
            const auto color = [&](QWidget* button)
            {
                return image.pixelColor(button->mapTo(bar, QPoint(4, 5)) * image.devicePixelRatio());
            };
            QVERIFY2(color(toggle) != color(theme), qPrintable(skin.id));
            toggle->click();
            reader::settle();
            QCOMPARE(toggle->text(), QString("动态背景"));
            QVERIFY(r.find_action("切换背景")->isEnabled());
            QCOMPARE(theme->geometry(), before);
            toggle->click();
            theme->click();
        }
        QCOMPARE(settings_manager().get_theme_id(), app_themes().first().id);
    }

    void dynamic_background_leaves_theme_alone()
    {
        QSettings("TXTReader", "TXTReader").setValue("theme", "dark");
        reader r;
        r.open_and_wait(write_book("dynamic.txt", 3, 60));
        const auto pixel = [&r](const QWidget* widget, const QPoint& point) { return r.window->grab().toImage().pixelColor(widget->mapTo(r.window, point)); };
        const auto* tool_bar = r.window->findChild<QToolBar*>();
        const QColor chrome = pixel(tool_bar, {3, 10});
        r.click_action("动态背景");
        QCOMPARE(pixel(tool_bar, {3, 10}), chrome);
        QVERIFY(pixel(r.view->viewport(), {4, 4}).lightnessF() < 0.2);
        QVERIFY(pixel(r.view->viewport(), {4, 4}) != find_reading_background("charcoal").color);
        r.click_action("动态背景");
        QCOMPARE(pixel(r.view->viewport(), {4, 4}), find_reading_background("charcoal").color);
    }

    void hiding_and_minimizing_pause_reading_until_restored()
    {
        reader r;
        r.open_and_wait(write_book("hidden.txt", 3, 60));
        r.click_action("动态背景");
        r.click_action("自动滚动");
        auto* bar = r.view->verticalScrollBar();
        QTRY_VERIFY(bar->value() > 0);
        for (bool minimize : {false, true})
        {
            if (minimize)
            {
                r.window->showMinimized();
            }
            else
            {
                r.window->hide();
            }
            const int paused = bar->value();
            QTest::qWait(240);
            QCOMPARE(bar->value(), paused);
            r.window->showNormal();
            QTRY_VERIFY(bar->value() > paused);
            QVERIFY(r.find_action("动态背景")->isChecked());
        }
    }

    void splitter_stays_still_until_hovered()
    {
        QSettings("TXTReader", "TXTReader").setValue("theme", "xp");
        reader r;
        r.open_and_wait(write_book("splitter.txt", 3, 60));
        auto* handle = r.window->findChild<QSplitter*>()->handle(1);
        const auto edge = [handle] { return handle->grab().toImage(); };
        const auto move_to = [&r](QWidget* widget)
        {
            QTest::mouseMove(r.window->windowHandle(), widget->mapTo(r.window, widget->rect().center()));
        };
        move_to(r.view);
        const QImage idle = edge();
        QTest::qWait(650);
        QCOMPARE(edge(), idle);
        move_to(handle);
        QTRY_VERIFY(edge() != idle);
        move_to(r.view);
        QTRY_COMPARE(edge(), idle);
    }

    // 不上屏的窗口仍算可见但不暴露，与切到其他工作区时相同
    void dynamic_background_pauses_while_the_window_is_not_exposed()
    {
        reader r;
        r.open_and_wait(write_book("unexposed.txt", 3, 60));
        r.click_action("动态背景");
        const auto paper = [&r] { return r.view->viewport()->grab().toImage().pixelColor(4, 4); };

        r.window->hide();
        QTRY_VERIFY(!r.window->windowHandle()->isExposed());
        r.window->setAttribute(Qt::WA_DontShowOnScreen);
        r.window->show();
        QVERIFY(r.view->isVisible());
        QVERIFY(!r.window->windowHandle()->isExposed());
        const QColor still_paper = paper();
        QTest::qWait(2600);
        QCOMPARE(paper(), still_paper);

        r.window->hide();
        r.window->setAttribute(Qt::WA_DontShowOnScreen, false);
        r.window->show();
        QTRY_VERIFY(r.window->windowHandle()->isExposed());
        QTRY_VERIFY(paper() != still_paper);
    }

    void scrolling_repaints_only_newly_exposed_lines()
    {
        class painted_area final : public QObject
        {
           public:
            bool eventFilter(QObject* watched, QEvent* event) override
            {
                if (event->type() == QEvent::Paint)
                {
                    for (const QRect& rect : static_cast<QPaintEvent*>(event)->region())
                    {
                        pixels += rect.width() * rect.height();
                    }
                }
                return QObject::eventFilter(watched, event);
            }
            int pixels = 0;
        } painted;

        reader r;
        r.open_and_wait(write_book("local-scroll.txt", 3, 200));
        QWidget* viewport = r.view->viewport();
        auto* bar = r.view->verticalScrollBar();
        bar->setValue(600);
        r.settle();
        viewport->installEventFilter(&painted);
        for (int delta : {1, 1, -1, 9, 2, -2, 4, -4})
        {
            painted.pixels = 0;
            bar->setValue(bar->value() + delta);
            QTRY_VERIFY(painted.pixels > 0);
            // Qt 只能搬移整数个物理像素，非整数位移的绘制结果由下一项测试核对。
            const qreal pixels = delta * viewport->devicePixelRatioF();
            if (qFuzzyCompare(pixels, qreal(qRound(pixels))))
            {
                QVERIFY(painted.pixels < viewport->width() * viewport->height() / 4);
            }
        }
    }

    void scrolling_matches_a_full_repaint_in_both_directions()
    {
        if (QGuiApplication::platformName() != "offscreen")
        {
            QSKIP("需要 offscreen 平台读取已上屏的画面");
        }
        reader r;
        r.open_and_wait(write_book("scroll-repaint.txt", 3, 200));
        QWidget* viewport = r.view->viewport();
        const auto image = [&]
        {
            const auto origin = viewport->mapTo(r.window, QPoint());
            return r.window->screen()->grabWindow(r.window->winId(), origin.x(), origin.y(), viewport->width(), viewport->height()).toImage();
        };
        auto* bar = r.view->verticalScrollBar();
        const auto check_scroll = [&](int y)
        {
            bar->setValue(y);
            QCoreApplication::sendPostedEvents(r.window, QEvent::UpdateRequest);
            const auto scrolled = image();
            QVERIFY(!scrolled.isNull());
            viewport->repaint();
            const auto repainted = image();
            if (!r.window->isFullScreen() || repainted == scrolled)
            {
                QCOMPARE(repainted, scrolled);
                return;
            }
            // 全屏时字形会跨过窗口上沿，Qt 裁剪后的抗锯齿可能相差一个色阶。
            QCOMPARE(repainted.size(), scrolled.size());
            for (int row = 0; row < scrolled.height(); ++row)
            {
                for (int x = 0; x < scrolled.width(); ++x)
                {
                    const auto a = scrolled.pixel(x, row);
                    const auto b = repainted.pixel(x, row);
                    QVERIFY(qAbs(qRed(a) - qRed(b)) <= 1 && qAbs(qGreen(a) - qGreen(b)) <= 1 && qAbs(qBlue(a) - qBlue(b)) <= 1);
                }
            }
        };
        for (int y : {500, 501, 502, 501, 510, 512, 510, 514, 510, 524, 607, 603, 577, 512, 0})
        {
            check_scroll(y);
        }

        // 换行位置和缩放边条的覆盖范围都会随窗口变化。
        for (int width : {997, 1031, 1024})
        {
            r.window->resize(width, 768);
            r.settle();
            check_scroll(500);
            check_scroll(504);
            check_scroll(500);
        }
        for (const char* action : {"切换主题", "目录", "全屏", "全屏"})
        {
            r.click_action(action);
            r.settle();
            check_scroll(504);
            check_scroll(500);
        }

        const auto dialogue = QStringLiteral("哈哈哈哈哈，他望着远处的灯火，低声说道。  天亮了。").repeated(800);
        r.open_and_wait(write_file("scroll-matches.txt", dialogue.toUtf8()));
        for (const QString& keyword : {QStringLiteral("的"), QStringLiteral("说道"), QStringLiteral("哈哈"), QStringLiteral("。  ")})
        {
            r.view->set_search_highlight(keyword, {0, dialogue.indexOf(keyword)});
            r.settle();
            check_scroll(0);
            check_scroll(2);
            check_scroll(1);
            check_scroll(12000);
            check_scroll(12033);
            check_scroll(11996);
        }
    }

    void search_highlights_follow_the_current_match_and_paper()
    {
        novel_view view;
        view.resize(760, 500);
        reading_style style;
        style.font.setPixelSize(51);
        view.set_reading_style(style);
        view.show();
        const QString text = QStringLiteral("灯火映江，灯火连天。\n山间又见灯火。");
        view.append_chapter_content(0, text, false);
        const auto frame = [&] { return view.viewport()->grab().toImage(); };
        const auto plain = frame();
        view.set_search_highlight("灯火", {0, 0});
        const auto first = frame();
        QVERIFY(first != plain);
        view.set_search_highlight("灯火", {0, text.indexOf("灯火", 1)});
        const auto next = frame();
        QVERIFY(first != next);

        auto paper = reading_backgrounds().first();
        paper.highlight = QColor("#204060");
        view.set_background(paper);
        const auto recolored = frame();
        QVERIFY(recolored != next);
        paper.color = QColor("#e0eaff");
        view.set_background(paper);
        const auto changed = frame();
        view.clear_search();
        view.set_search_highlight("灯火", {0, text.indexOf("灯火", 1)});
        QCOMPARE(frame(), changed);

        view.set_background(reading_backgrounds().first());
        view.set_search_highlight("江", {0, text.indexOf("江")});
        QVERIFY(frame() != next);
        view.clear_search();
        QCOMPARE(frame(), plain);
    }

    void changing_the_book_and_ink_repaints_the_same_lines()
    {
        novel_view view;
        view.resize(760, 500);
        reading_style style;
        style.font.setPixelSize(51);
        view.set_reading_style(style);
        view.show();
        const auto first = QStringLiteral("江水连天，远处灯火摇曳。").repeated(30);
        const auto second = QStringLiteral("青山依旧，岸边细雨霏霏。").repeated(30);
        view.append_chapter_content(0, first, false);
        const auto original = view.viewport()->grab().toImage();
        view.clear_content();
        view.append_chapter_content(0, second, false);
        const auto changed = view.viewport()->grab().toImage();
        QVERIFY(original != changed);

        auto paper = reading_backgrounds().first();
        paper.text = Qt::blue;
        view.set_background(paper);
        const auto blue = view.viewport()->grab().toImage();
        QVERIFY(blue != changed);
        view.set_background(reading_backgrounds().first());
        QCOMPARE(view.viewport()->grab().toImage(), changed);

        style.font.setPixelSize(58);
        view.set_reading_style(style);
        QVERIFY(view.viewport()->grab().toImage() != changed);
        style.font.setPixelSize(51);
        view.set_reading_style(style);
        QCOMPARE(view.viewport()->grab().toImage(), changed);
    }

    void automatic_scrolling_with_dynamic_background_keeps_the_reading_position()
    {
        reader r;
        r.open_and_wait(write_book("dynamic-scroll.txt", 2, 2000));
        r.click_action("动态背景");
        auto* scroll = r.find_action("自动滚动");
        QVERIFY(scroll);
        scroll->trigger();
        auto* bar = r.view->verticalScrollBar();
        QTRY_VERIFY(bar->value() > 0);
        scroll->trigger();
        const auto position = bar->value();
        r.click_action("动态背景");
        r.settle();
        QCOMPARE(bar->value(), position);
    }

    void dynamic_background_follows_brightness_of_selected_background()
    {
        // 亮色主题也可以选深色背景
        QSettings("TXTReader", "TXTReader").setValue("background/light", "ink");
        reader r;
        r.open_and_wait(write_book("dynamic-ink.txt", 3, 60));
        const auto lightness = [&r] { return r.view->viewport()->grab().toImage().pixelColor(4, 4).lightnessF(); };
        r.click_action("动态背景");
        QVERIFY(lightness() < 0.2);
        r.click_action("切换主题");    // 暗色主题
        QVERIFY(lightness() < 0.2);
        r.click_action("切换主题");    // XP，默认浅色背景
        QVERIFY(lightness() > 0.8);
    }

    void dynamic_background_keeps_text_readable()
    {
        const auto luminance = [](const QColor& color)
        {
            const auto channel = [](qreal value) { return value <= 0.03928 ? value / 12.92 : std::pow((value + 0.055) / 1.055, 2.4); };
            return (0.2126 * channel(color.redF())) + (0.7152 * channel(color.greenF())) + (0.0722 * channel(color.blueF()));
        };
        for (const bool dark : {false, true})
        {
            const qreal text = luminance(find_reading_background(dark ? "charcoal" : "cream").text);
            for (const QColor& color : dynamic_background_colors(dark))
            {
                const qreal background = luminance(color);
                const qreal contrast = (std::max(text, background) + 0.05) / (std::min(text, background) + 0.05);
                QVERIFY2(contrast >= 7.0, qPrintable(color.name()));
            }
        }
    }

    void legacy_theme_is_split_into_theme_and_background_data()
    {
        QTest::addColumn<QString>("stored");
        QTest::addColumn<QString>("theme");
        QTest::addColumn<QString>("background");
        QTest::newRow("green") << "green" << "light" << "green";
        QTest::newRow("night") << "night" << "dark" << "charcoal";
        QTest::newRow("ink") << "ink" << "dark" << "ink";
        QTest::newRow("xp") << "xp" << "xp" << "ivory";
        QTest::newRow("unknown") << "???" << "light" << "cream";
    }

    void legacy_theme_is_split_into_theme_and_background()
    {
        QFETCH(QString, stored);
        QFETCH(QString, theme);
        QFETCH(QString, background);
        QSettings("TXTReader", "TXTReader").setValue("theme", stored);
        for (int run = 0; run < 2; ++run)
        {
            const settings_manager settings;
            QCOMPARE(settings.get_theme_id(), theme);
            QCOMPARE(settings.get_background_id(), background);
        }
    }

    void body_uses_background_text_color()
    {
        for (const auto& background : reading_backgrounds())
        {
            QSettings("TXTReader", "TXTReader").setValue("background/light", background.id);
            reader r;
            r.open_and_wait(write_book("colors.txt", 3, 30));
            r.view->verticalScrollBar()->setValue(600);
            const QImage image = r.view->grab().toImage().convertToFormat(QImage::Format_RGB32);
            bool found = false;
            for (int y = 0; y < image.height() && !found; ++y)
            {
                for (int x = 0; x < image.width() && !found; ++x)
                {
                    found = image.pixelColor(x, y) == background.text;
                }
            }
            QVERIFY2(found, qPrintable(background.id));
        }
    }

    void status_labels_are_plain_text()
    {
        reader r;
        auto* status = r.window->findChild<reading_status_bar*>();
        for (const auto* label : status->findChildren<QLabel*>())
        {
            QCOMPARE(label->textFormat(), Qt::PlainText);
        }
    }

    void themes_and_backgrounds_are_readable()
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
        for (const auto& theme : app_themes())
        {
            for (const QColor& surface : {theme.window, theme.base})
            {
                QVERIFY2(contrast(theme.text, surface) >= 7.0, qPrintable(theme.id));
                QVERIFY2(contrast(theme.muted_text, surface) >= 4.5, qPrintable(theme.id));
                QVERIFY2(contrast(theme.accent, surface) >= 4.0, qPrintable(theme.id));
            }
            QVERIFY2(contrast(theme.accent_text, theme.accent) >= 4.5, qPrintable(theme.id));
        }
        for (const auto& background : reading_backgrounds())
        {
            QVERIFY2(contrast(background.text, background.color) >= 7.0, qPrintable(background.id));
            QVERIFY2(contrast(background.heading, background.color) >= 7.0, qPrintable(background.id));
            QVERIFY2(contrast(background.highlighted_text, background.highlight) >= 4.5, qPrintable(background.id));
        }
    }

    void full_screen_search_feedback_does_not_move_the_page()
    {
        reader r;
        r.open_and_wait(write_book("feedback.txt", 3, 30));
        r.click_action("目录");
        r.click_action("全屏");
        QTRY_VERIFY(r.window->isFullScreen());
        reader::settle();
        const QRect before = r.view->geometry();
        r.click_action("搜索");
        r.search("没有这个词");
        auto* feedback = r.window->findChild<QLabel*>("searchFeedback");
        QVERIFY(feedback && feedback->isVisible());
        QCOMPARE(feedback->text(), QString("找到 0 个结果"));
        QCOMPARE(r.view->geometry(), before);
        QVERIFY(!r.window->findChild<QToolBar*>()->isVisible());
        QVERIFY(!sidebar_list(r, "searchResultList")->isVisible());
        QTRY_VERIFY(!feedback->isVisible());
        QVERIFY(r.window->isFullScreen());
    }

    void search_rows_keep_their_height_across_themes()
    {
        reader r;
        r.open_and_wait(write_book("row-height.txt", 10, 30));
        r.search("竹林");
        auto* results = sidebar_list(r, "searchResultList");
        QTRY_VERIFY(results->model()->rowCount() > 0);
        const auto first = results->model()->index(0, 0);
        const int height = results->visualRect(first).height();
        QVERIFY(height >= results->fontMetrics().height() + 8);
        for (int i = 0; i < app_themes().size(); ++i)
        {
            r.click_action("切换主题");
            reader::settle();
            QCOMPARE(results->visualRect(first).height(), height);
            QCOMPARE(results->indexAt(QPoint(4, height)).row(), 1);
        }
    }

    void full_screen_hides_chrome_and_search_brings_it_back()
    {
        reader r;
        r.open_and_wait(write_book("full.txt", 3, 30));
        auto* tool_bar = r.window->findChild<QToolBar*>();
        r.window->activateWindow();
        QTest::keyClick(r.window, Qt::Key_P, Qt::ControlModifier);
        QTRY_VERIFY(r.window->isFullScreen());
        QVERIFY(!tool_bar->isVisible());
        QTest::keyClick(r.window, Qt::Key_Slash);
        QTRY_VERIFY(r.search_input->hasFocus());
        QTest::keyClick(r.window, Qt::Key_Escape);
        QVERIFY(!r.search_input->hasFocus());
        QVERIFY(!tool_bar->isVisible());
        QVERIFY(r.window->isFullScreen());
        QTest::keyClick(r.window, Qt::Key_Escape);
        QTRY_VERIFY(!r.window->isFullScreen());
        QVERIFY(tool_bar->isVisible());
        QTest::keyClick(r.window, Qt::Key_P, Qt::ControlModifier);
        QTRY_VERIFY(r.window->isFullScreen());
        QTest::keyClick(r.window, Qt::Key_P, Qt::ControlModifier);
        QTRY_VERIFY(!r.window->isFullScreen());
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
