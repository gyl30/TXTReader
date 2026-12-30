#include "settings_manager.h"
#include <algorithm>
#include <QEvent>
#include <QFontDatabase>
#include <QFileInfo>
#include <QtMath>
#include "log.h"
#include "src/parser/chapter_parser.h"
#include "src/ui/reading_background.h"
#include "src/ui/app_theme.h"

static const char* kSelfName = "TXTReader";
static const char* kRecentFiles = "recent_files";
static const char* kLastTextOffset = "last_text_offset";
static const char* kBookmarks = "bookmarks";    // 路径分组下的字段名，也是以内容标识为键的分组名
static const char* kContentProgressGroup = "content_progress";    // 以内容标识为键，值为文本偏移
// 旧版本的进度字段，只读，用于迁移
static const char* kLastChapterIndex = "last_chapter_index";
static const char* kLastScrollRatio = "last_scroll_ratio";
static const char* kChapterRegex = "chapter_regex";
static const char* kViewFont = "view_font";
static const char* kLineSpacing = "line_spacing";
static const char* kLetterSpacing = "letter_spacing";
static const char* kMaxCharsPerLine = "max_chars_per_line";
static const char* kTheme = "theme";
static const char* kBackgroundGroup = "background";    // 以主题 id 为键
static const char* kSidebarWidth = "sidebar_width";
static const char* kAutoScrollSpeed = "auto_scroll_speed";

static QFont default_font(qreal font_size)
{
    const QStringList preferred_families = {"Microsoft YaHei UI", "Noto Sans CJK SC", "PingFang SC", "WenQuanYi Zen Hei"};
    const auto families = QFontDatabase::families();

    for (const QString& family : preferred_families)
    {
        if (families.contains(family, Qt::CaseInsensitive))
        {
            QFont font(family);
            font.setPointSizeF(font_size);
            return font;
        }
    }

    QFont font("sans-serif");
    font.setPointSizeF(font_size);
    return font;
}

settings_manager::settings_manager(QObject* parent) : QObject(parent), settings_(kSelfName, kSelfName)
{
    load_defaults();
    sync_timer_.setSingleShot(true);
    connect(&sync_timer_, &QTimer::timeout, this, &settings_manager::flush_pending);
}

settings_manager::~settings_manager()
{
    writer_.quit();
    writer_.wait();
}

QSettings& settings_manager::pending_settings()
{
    constexpr int idle_ms = 150;
    constexpr int max_wait_ms = 1000;
    if (!pending_)
    {
        pending_ = std::make_unique<QSettings>(kSelfName, kSelfName);
        pending_->installEventFilter(this);
        batch_age_.start();
        sync_timer_.start(idle_ms);
    }
    else if (sync_timer_.interval() > 0 && batch_age_.elapsed() < max_wait_ms - idle_ms)
    {
        sync_timer_.start();
    }
    return *pending_;
}

bool settings_manager::eventFilter(QObject* watched, QEvent* event)
{
    // QSettings 会自动投递写盘事件。同进程仍能立即读取 setValue 写入的值。
    return (watched == pending_.get() && event->type() == QEvent::UpdateRequest) || QObject::eventFilter(watched, event);
}

void settings_manager::flush_pending()
{
    if (!writer_.isRunning())
    {
        writer_.start();
    }
    // QSettings 析构会同步尚未写入的修改。移交后界面不会再访问这一批。
    auto* batch = pending_.release();
    batch->removeEventFilter(this);
    batch->moveToThread(&writer_);
    batch->deleteLater();
}

static QString background_key(const QString& theme_id) { return QString("%1/%2").arg(kBackgroundGroup, theme_id); }

// 旧版本的主题同时决定背景，把它拆成主题和背景两项。
void settings_manager::split_legacy_theme()
{
    const QString legacy_id = settings_.value(kTheme).toString();
    QString theme_id;
    QString background_id = legacy_id;
    if (legacy_id == "night")
    {
        theme_id = "dark";
        background_id = "charcoal";
    }
    else if (legacy_id == "ink")
    {
        theme_id = "dark";
    }
    else if (find_reading_background(legacy_id).id == legacy_id)
    {
        theme_id = "light";
    }
    else
    {
        return;
    }
    settings_.setValue(kTheme, theme_id);
    settings_.setValue(background_key(theme_id), background_id);
}

void settings_manager::load_defaults()
{
    split_legacy_theme();
    const QVariant stored_font = settings_.value(kViewFont);
    view_font_ = stored_font.isValid() ? stored_font.value<QFont>() : default_font(38.0);
    line_spacing_ = settings_.value(kLineSpacing, 1.5).toReal();
    letter_spacing_ = settings_.value(kLetterSpacing, 1.5).toReal();
    max_chars_per_line_ = settings_.value(kMaxCharsPerLine, reading_style().max_chars_per_line).toInt();
    theme_id_ = find_app_theme(settings_.value(kTheme).toString()).id;
    auto_scroll_speed_ = qMax(3, settings_.value(kAutoScrollSpeed, 60).toInt());
}

static QString progress_group(const QString& file_path)
{
    const QString absolute_path = QFileInfo(file_path).absoluteFilePath();
    return QString::fromLatin1(absolute_path.toUtf8().toBase64(QByteArray::Base64UrlEncoding));
}

static QString content_progress_key(const QString& content_id) { return QString("%1/%2").arg(kContentProgressGroup, content_id); }

// 行内偏移只适用于相同正文。内容更新后仅按路径恢复文字位置。
static QString line_inset_key(const QString& content_id) { return QStringLiteral("line_inset/") + content_id; }

int settings_manager::load_line_inset(const QString& content_id) const { return settings_.value(line_inset_key(content_id)).toInt(); }

void settings_manager::save_progress(const QString& file_path, const QString& content_id, qsizetype text_offset, int line_inset)
{
    const bool unchanged = file_path == last_saved_file_path_ && content_id == last_saved_content_id_ &&
                           text_offset == last_saved_text_offset_ && line_inset == last_saved_line_inset_;
    if (file_path.isEmpty() || content_id.isEmpty() || text_offset < 0 || unchanged)
    {
        return;
    }

    auto& pending = pending_settings();
    pending.setValue(progress_group(file_path) + '/' + kLastTextOffset, static_cast<qlonglong>(text_offset));
    pending.setValue(content_progress_key(content_id), static_cast<qlonglong>(text_offset));

    pending.setValue(line_inset_key(content_id), line_inset);
    last_saved_line_inset_ = line_inset;
    last_saved_file_path_ = file_path;
    last_saved_content_id_ = content_id;
    last_saved_text_offset_ = text_offset;

    LOG_INFO("progress saved {} offset {}", file_path.toStdString(), text_offset);
}

static saved_progress read_progress(const QSettings& settings, const QString& file_path)
{
    saved_progress progress;
    const QString prefix = progress_group(file_path) + '/';
    if (settings.contains(prefix + kLastTextOffset))
    {
        progress.text_offset = static_cast<qsizetype>(settings.value(prefix + kLastTextOffset).toLongLong());
    }
    else if (settings.contains(prefix + kLastChapterIndex))
    {
        txtreader::parser::LegacyProgress legacy;
        legacy.chapter_index = settings.value(prefix + kLastChapterIndex).toInt();
        legacy.ratio = settings.value(prefix + kLastScrollRatio, 0.0).toDouble();
        legacy.regex = settings.value(kChapterRegex, txtreader::parser::legacy_default_chapter_regex()).toString();
        const QVariantList recent_files = settings.value(kRecentFiles).toList();
        for (const QVariant& recent : recent_files)
        {
            const QVariantMap file_info = recent.toMap();
            if (file_info.value("filePath").toString() == file_path)
            {
                legacy.regex = file_info.value("regex").toString();
                break;
            }
        }
        // 新版本可能已经把全局正则改写成新的默认值，旧进度一定不是按它算的。
        if (legacy.regex == txtreader::parser::default_chapter_regex() || txtreader::parser::is_former_default_chapter_regex(legacy.regex))
        {
            legacy.regex = txtreader::parser::legacy_default_chapter_regex();
        }
        progress.legacy = legacy;
    }
    return progress;
}

std::optional<qsizetype> settings_manager::load_content_progress(const QString& content_id) const
{
    const QVariant text_offset = settings_.value(content_progress_key(content_id));
    return text_offset.isValid() ? std::optional<qsizetype>(text_offset.toLongLong()) : std::nullopt;
}

static QString path_bookmarks_key(const QString& file_path) { return QString("%1/%2").arg(progress_group(file_path), kBookmarks); }

static QString content_bookmarks_key(const QString& content_id) { return QString("%1/%2").arg(kBookmarks, content_id); }

void settings_manager::save_bookmarks(const QString& file_path, const QString& content_id, const QList<qsizetype>& bookmarks)
{
    QStringList offsets;
    for (const qsizetype offset : bookmarks)
    {
        offsets.append(QString::number(offset));
    }
    const auto stored = offsets.join(' ');
    settings_.setValue(path_bookmarks_key(file_path), stored);
    settings_.setValue(content_bookmarks_key(content_id), stored);
}

QList<qsizetype> settings_manager::load_bookmarks(const QString& file_path, const QString& content_id) const
{
    const QString key = content_bookmarks_key(content_id);
    const QString stored = settings_.value(settings_.contains(key) ? key : path_bookmarks_key(file_path)).toString();
    QList<qsizetype> bookmarks;
    for (const QString& offset : stored.split(' ', Qt::SkipEmptyParts))
    {
        bookmarks.append(offset.toLongLong());
    }
    return bookmarks;
}

void settings_manager::record_book_opened(const QString& file_path, const QString& content_id, qsizetype start_offset, int line_inset)
{
    const QVariantList previous = settings_.value(kRecentFiles).toList();
    QVariantList recent_files = previous;
    const auto is_superseded = [&](const QVariant& recent)
    {
        const QVariantMap file_info = recent.toMap();
        const QString recent_path = file_info.value("filePath").toString();
        return recent_path == file_path || (file_info.value("contentId").toString() == content_id && !QFileInfo::exists(recent_path));
    };
    recent_files.erase(std::remove_if(recent_files.begin(), recent_files.end(), is_superseded), recent_files.end());

    QVariantMap file_info;
    file_info["filePath"] = file_path;
    const QVariant stored_regex = settings_.value(kChapterRegex);
    const QString regex = upgrade_regex(stored_regex.toString());
    if (!stored_regex.isValid())
    {
        pending_settings().setValue(kChapterRegex, regex);
    }
    file_info["regex"] = regex;
    file_info["contentId"] = content_id;

    recent_files.prepend(file_info);

    while (recent_files.size() > 10)
    {
        recent_files.removeLast();
    }

    if (recent_files != previous)
    {
        pending_settings().setValue(kRecentFiles, recent_files);
    }
    save_progress(file_path, content_id, start_offset, line_inset);
    if (pending_)
    {
        sync_timer_.start(0);
    }
}

QVariantList settings_manager::get_recent_files()
{
    settings_.sync();
    QVariantList recent_files = settings_.value(kRecentFiles).toList();
    for (QVariant& recent : recent_files)
    {
        QVariantMap file_info = recent.toMap();
        file_info["regex"] = upgrade_regex(file_info.value("regex").toString());
        recent = file_info;
    }
    return recent_files;
}

void settings_manager::remove_recent_file(const QString& file_path)
{
    QVariantList recent_files = settings_.value(kRecentFiles).toList();
    for (int i = 0; i < recent_files.size(); ++i)
    {
        if (recent_files[i].toMap().value("filePath").toString() == file_path)
        {
            recent_files.removeAt(i);
            break;
        }
    }
    settings_.setValue(kRecentFiles, recent_files);
}

void settings_manager::clear_recent_files()
{
    settings_.remove(kRecentFiles);
}

static void store_chapter_regex(QSettings& settings, const QString& regex)
{
    const QVariant stored = settings.value(kChapterRegex);
    if (!stored.isValid() && regex == txtreader::parser::default_chapter_regex())
    {
        return;
    }
    if (!stored.isValid() || stored.toString() != regex)
    {
        settings.setValue(kChapterRegex, regex);
    }
}

void settings_manager::set_chapter_regex(const QString& regex) { store_chapter_regex(settings_, regex); }

book_open_settings settings_manager::prepare_book_open(const QString& file_path, const std::optional<QString>& requested_regex)
{
    // 工作线程使用自己的实例同步其他窗口的修改，旧进度必须按改写前的规则解释。
    QSettings settings(kSelfName, kSelfName);
    settings.sync();
    auto progress = read_progress(settings, file_path);
    QString regex = requested_regex ? *requested_regex : upgrade_regex(settings.value(kChapterRegex).toString());
    const auto error = txtreader::parser::chapter_regex_error(regex);
    if (!error.isEmpty())
    {
        LOG_WARN("ignore invalid chapter regex {}: {}", regex.toStdString(), error.toStdString());
        regex = txtreader::parser::default_chapter_regex();
    }
    store_chapter_regex(settings, regex);
    return {progress, regex};
}

QString settings_manager::upgrade_regex(const QString& regex)
{
    if (regex.isEmpty() || txtreader::parser::is_former_default_chapter_regex(regex))
    {
        return txtreader::parser::default_chapter_regex();
    }
    return regex;
}

QString settings_manager::get_chapter_regex()
{
    settings_.sync();
    return upgrade_regex(settings_.value(kChapterRegex).toString());
}

QFont settings_manager::get_font() const { return view_font_; }

void settings_manager::set_font(const QFont& font)
{
    if (view_font_ != font)
    {
        view_font_ = font;
        pending_settings().setValue(kViewFont, view_font_);
        emit reading_style_changed();
    }
}

void settings_manager::set_line_spacing(qreal spacing)
{
    spacing = qMax(0.5, spacing);
    if (line_spacing_ != spacing)
    {
        line_spacing_ = spacing;
        pending_settings().setValue(kLineSpacing, line_spacing_);
        emit reading_style_changed();
    }
}

void settings_manager::set_letter_spacing(qreal spacing)
{
    spacing = qMax(0.0, spacing);
    if (letter_spacing_ != spacing)
    {
        letter_spacing_ = spacing;
        pending_settings().setValue(kLetterSpacing, letter_spacing_);
        emit reading_style_changed();
    }
}

reading_style settings_manager::get_reading_style() const { return {view_font_, line_spacing_, letter_spacing_, max_chars_per_line_}; }

QString settings_manager::get_theme_id() const { return theme_id_; }

void settings_manager::set_theme_id(const QString& theme_id)
{
    if (theme_id_ != theme_id)
    {
        theme_id_ = theme_id;
        pending_settings().setValue(kTheme, theme_id);
        emit theme_changed();
    }
}

QString settings_manager::get_background_id() const
{
    return settings_.value(background_key(theme_id_), find_app_theme(theme_id_).default_background).toString();
}

void settings_manager::set_background_id(const QString& background_id)
{
    if (get_background_id() != background_id)
    {
        pending_settings().setValue(background_key(theme_id_), background_id);
        emit background_changed();
    }
}

int settings_manager::get_sidebar_width() const
{
    return settings_.value(kSidebarWidth, 250).toInt();
}

void settings_manager::set_sidebar_width(int width)
{
    pending_settings().setValue(kSidebarWidth, width);
}

int settings_manager::get_auto_scroll_speed() const { return auto_scroll_speed_; }

void settings_manager::set_auto_scroll_speed(int speed)
{
    speed = qMax(3, speed);
    if (auto_scroll_speed_ != speed)
    {
        auto_scroll_speed_ = speed;
        pending_settings().setValue(kAutoScrollSpeed, auto_scroll_speed_);
        emit auto_scroll_speed_changed(auto_scroll_speed_);
    }
}
