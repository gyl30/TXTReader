#include <optional>

#include <QRandomGenerator>
#include <QStringEncoder>
#include <QtTest>

#include "src/encoding/text_loader.h"
#include "src/parser/chapter_parser.h"

using namespace txtreader;

static std::optional<quint32> parameter(const char* name, quint32 fallback)
{
    if (!qEnvironmentVariableIsSet(name))
    {
        return fallback;
    }
    const QByteArray value = qgetenv(name);
    bool ok = false;
    const auto number = value.toUInt(&ok, 10);
    if (!ok || value.trimmed() != value)
    {
        return std::nullopt;
    }
    return number;
}

static void check_book(quint32 seed)
{
    QRandomGenerator random(seed);
    const bool custom = random.bounded(2);
    const QString pattern = custom ? QStringLiteral("^§[0-9]+ .*") : parser::default_chapter_regex();
    const int count = random.bounded(9);
    const QStringList words = {"溪流", "夜色", "薄雾", "やま", "café", "e\u0301", "한글", "🌙", "𠮷"};
    QString text;
    QList<parser::ChapterInfo> expected;
    if (count == 0 || random.bounded(2))
    {
        expected.append({count ? "[前言]" : "[全文]", 0, false});
        text = QStringLiteral("山海 🌊\n").repeated(random.bounded(1, 6));
    }
    for (int i = 1; i <= count; ++i)
    {
        const QString title = (custom ? QStringLiteral("§%1 ") : QStringLiteral("第%1章 ")).arg(i) + words[random.bounded(words.size())];
        expected.append({title, text.size()});
        text += title + "\n";
        const int lines = random.bounded(4, 9);
        for (int line = 0; line < lines; ++line)
        {
            QString paragraph = QStringLiteral("山路🌿 ");
            const int length = random.bounded(8, 17);
            for (int j = 0; j < length; ++j)
            {
                paragraph += words[random.bounded(words.size())];
            }
            // 默认规则会合并短章，生成足够长的正文以保留每一个标题。
            text += paragraph.repeated(custom ? 1 : 3) + "\n";
        }
    }
    if (random.bounded(2))
    {
        text.chop(1);
    }

    const QStringList endings = {"\n", "\r\n", "\r"};
    const QString ending = endings[random.bounded(endings.size())];
    const QList<QStringConverter::Encoding> encodings = {QStringEncoder::Utf8, QStringEncoder::Utf16LE, QStringEncoder::Utf16BE,
                                                         QStringEncoder::Utf32LE, QStringEncoder::Utf32BE};
    const auto format = encodings[random.bounded(encodings.size())];
    QStringEncoder encoder(format, QStringEncoder::Flag::WriteBom);
    const QByteArray bytes = encoder(QString(text).replace("\n", ending));
    QVERIFY(!encoder.hasError());
    const auto loaded = encoding::decode_text(bytes);
    QVERIFY(loaded.error.isEmpty());
    QCOMPARE(QString::fromStdString(loaded.encoding), QString::fromLatin1(encoder.name()));
    QCOMPARE(loaded.text, text);
    const auto chapters = parser::parse_chapters(loaded.text, pattern);
    QCOMPARE(chapters.size(), expected.size());
    for (int i = 0; i < expected.size(); ++i)
    {
        const auto& chapter = expected[i];
        QCOMPARE(chapters[i].title, chapter.title);
        QCOMPARE(chapters[i].offset, chapter.offset);
        QCOMPARE(chapters[i].has_heading, chapter.has_heading);
        const auto end = i + 1 < expected.size() ? expected[i + 1].offset : text.size();
        for (const auto pos : {chapter.offset, random.bounded(chapter.offset, end), end - 1})
        {
            const auto found = parser::locate(chapters, pos);
            QCOMPARE(found.chapter_index, i);
            QCOMPARE(found.offset, pos - chapter.offset);
        }
    }
}

class test_fuzz : public QObject
{
    Q_OBJECT

   private slots:
    void generated_books()
    {
        const auto first = parameter("TXTREADER_FUZZ_SEED", 0);
        const auto count = parameter("TXTREADER_FUZZ_CASES", 64);
        QVERIFY2(first, "TXTREADER_FUZZ_SEED 需要十进制 uint32");
        QVERIFY2(count && *count > 0, "TXTREADER_FUZZ_CASES 需要非零十进制 uint32");
        for (quint32 i = 0; i < *count; ++i)
        {
            const quint32 seed = *first + i;
            check_book(seed);
            if (QTest::currentTestFailed())
            {
                QFAIL(qPrintable(QStringLiteral("TXTREADER_FUZZ_SEED=%1 TXTREADER_FUZZ_CASES=1").arg(seed)));
            }
        }
    }
};

QTEST_GUILESS_MAIN(test_fuzz)
#include "test_fuzz.moc"
