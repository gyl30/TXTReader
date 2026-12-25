#include <QStringEncoder>
#include <QtTest>
#include <boost/locale.hpp>

#include "src/encoding/file_name_repair.h"
#include "src/encoding/text_loader.h"
#include "src/parser/chapter_parser.h"
#include "src/parser/legacy_progress.h"

using namespace txtreader;

static QByteArray encode(const QString& text, const char* encoding)
{
    return QByteArray::fromStdString(boost::locale::conv::from_utf(text.toStdString(), encoding));
}

static QStringList titles(const QString& text, const QString& regex = parser::default_chapter_regex())
{
    QStringList result;
    for (const auto& chapter : parser::parse_chapters(text, regex))
    {
        result.append(chapter.title);
    }
    return result;
}

static const QString kSentence = "夜色漸深，山間的風吹過竹林，他握緊了手中的長劍。\n";

class test_text : public QObject
{
    Q_OBJECT

   private slots:
    void decodes_common_encodings_data()
    {
        QTest::addColumn<QByteArray>("prefix");
        QTest::addColumn<QByteArray>("encoding");
        QTest::newRow("utf-8") << QByteArray() << QByteArray("UTF-8");
        QTest::newRow("utf-8 bom") << QByteArray("\xEF\xBB\xBF") << QByteArray("UTF-8");
        QTest::newRow("gb18030") << QByteArray() << QByteArray("GB18030");
        QTest::newRow("big5") << QByteArray() << QByteArray("BIG5");
        QTest::newRow("utf-16le") << QByteArray("\xFF\xFE") << QByteArray("UTF-16LE");
        QTest::newRow("utf-16be") << QByteArray("\xFE\xFF") << QByteArray("UTF-16BE");
    }

    void decodes_common_encodings()
    {
        QFETCH(QByteArray, prefix);
        QFETCH(QByteArray, encoding);
        const QString text = "第一章 開始\n" + kSentence.repeated(30) + "第二章 繼續\n" + kSentence.repeated(30);
        const auto loaded = encoding::decode_text(prefix + encode(text, encoding.constData()));
        QCOMPARE(loaded.text, text);
        QCOMPARE(titles(loaded.text), QStringList({"第一章 開始", "第二章 繼續"}));
    }

    void repairs_misread_file_names_data()
    {
        QTest::addColumn<QString>("name");
        QTest::addColumn<QByteArray>("actual");
        QTest::addColumn<QByteArray>("read_as");
        const QString title = "《儒道至圣》（校对版全本）作者：永恒之火.txt";
        QTest::newRow("gbk as latin-1") << title << QByteArray("GB18030") << QByteArray("ISO-8859-1");
        QTest::newRow("gbk as cp437") << title << QByteArray("GB18030") << QByteArray("CP437");
        QTest::newRow("gbk as cp850") << title << QByteArray("GB18030") << QByteArray("CP850");
        QTest::newRow("utf-8 as latin-1") << title << QByteArray("UTF-8") << QByteArray("ISO-8859-1");
        QTest::newRow("utf-8 as cp1252") << "《三体》全集.txt" << QByteArray("UTF-8") << QByteArray("CP1252");
        QTest::newRow("utf-8 as cp437") << title << QByteArray("UTF-8") << QByteArray("CP437");
        QTest::newRow("utf-8 as gbk") << "儒道至圣.txt" << QByteArray("UTF-8") << QByteArray("GB18030");
        QTest::newRow("mixed ascii") << "三体 Vol.1 [全本].txt" << QByteArray("GB18030") << QByteArray("ISO-8859-1");
        QTest::newRow("gbk only character") << "朱镕基传.txt" << QByteArray("GB18030") << QByteArray("ISO-8859-1");
        QTest::newRow("traditional") << "倚天屠龍記.txt" << QByteArray("GB18030") << QByteArray("ISO-8859-1");
    }

    void repairs_misread_file_names()
    {
        QFETCH(QString, name);
        QFETCH(QByteArray, actual);
        QFETCH(QByteArray, read_as);
        const QString misread =
            QString::fromStdString(boost::locale::conv::to_utf<char>(encode(name, actual.constData()).toStdString(), read_as.toStdString()));
        QVERIFY(misread != name);
        QCOMPARE(encoding::repair_file_name(misread), name);
    }

    void keeps_normal_file_names_data()
    {
        QTest::addColumn<QString>("name");
        QTest::newRow("empty") << "";
        QTest::newRow("ascii") << "The Three-Body Problem.txt";
        QTest::newRow("chinese") << "三体.第一部.txt";
        QTest::newRow("traditional chinese") << "倚天屠龍記.txt";
        QTest::newRow("japanese") << "吾輩は猫である.txt";
        QTest::newRow("korean") << "소나기.txt";
        QTest::newRow("cyrillic") << "Война и мир.txt";
        QTest::newRow("greek") << "Οδύσσεια.txt";
        QTest::newRow("typographic punctuation") << "Alice’s “Adventures” – 1….txt";
        QTest::newRow("accented") << "Pokémon à Noël.txt";
        QTest::newRow("adjacent accents") << "La fille créée.txt";
        QTest::newRow("invalid gb18030") << QString::fromLatin1("\xC8\xE5\xB5\xC0\xFF.txt");
        QTest::newRow("truncated") << QString::fromLatin1("\xC8\xE5\xB5\xC0\xD6");
        QTest::newRow("misread mixed with chinese") << "三体" + QString::fromLatin1("\xC8\xE5\xB5\xC0");
    }

    void keeps_normal_file_names()
    {
        QFETCH(QString, name);
        QCOMPARE(encoding::repair_file_name(name), name);
    }

    void skips_damaged_bytes_data()
    {
        QTest::addColumn<QByteArray>("encoding");
        QTest::addColumn<QByteArray>("damage");
        QTest::newRow("gb18030 invalid byte") << QByteArray("GB18030") << QByteArray("\xFF");
        QTest::newRow("gb18030 truncated at end") << QByteArray("GB18030") << QByteArray("\xD2");
        QTest::newRow("uhc consumed before error") << QByteArray("UHC") << QByteArray("\xA2\xE8");
    }

    void skips_damaged_bytes()
    {
        QFETCH(QByteArray, encoding);
        QFETCH(QByteArray, damage);
        const QString text = encoding == "UHC" ? QString("제1장 시작\n밤이 깊어지고 산바람이 대나무 숲을 스쳐 지나갔다. 똠방각하 펲시콜라\n").repeated(30) : kSentence.repeated(30);
        QCOMPARE(encoding::decode_text(encode(text, encoding.constData()) + damage).text, text);
    }

    void detects_encoding_after_long_ascii_header_data()
    {
        QTest::addColumn<QByteArray>("encoding");
        QTest::newRow("utf-8") << QByteArray("UTF-8");
        QTest::newRow("gb18030") << QByteArray("GB18030");
    }

    void detects_encoding_after_long_ascii_header()
    {
        QFETCH(QByteArray, encoding);
        const QString text = QString(5000, '=') + "\n" + kSentence.repeated(30);
        QCOMPARE(encoding::decode_text(encode(text, encoding.constData())).text, text);
    }

    void normalizes_newlines() { QCOMPARE(encoding::decode_text("a\r\nb\rc\n").text, QString("a\nb\nc\n")); }

    void reports_unreadable_file() { QVERIFY(!encoding::load_text_file("/nonexistent/novel.txt").error.isEmpty()); }

    void recognizes_chapter_titles_data()
    {
        QTest::addColumn<QString>("line");
        QTest::addColumn<bool>("is_title");
        QTest::newRow("plain") << "第一章 开始" << true;
        QTest::newRow("zero") << "第一百零一章 归来" << true;
        QTest::newRow("circle zero") << "第一〇一章 归来" << true;
        QTest::newRow("digits") << "第12章" << true;
        QTest::newRow("indented") << "　　第三章 夜行" << true;
        QTest::newRow("volume prefix") << "第一卷 风起 第三章 夜行" << true;
        QTest::newRow("volume prefix without space") << "第一卷第三章 夜行" << true;
        QTest::newRow("book prefix") << "【某书】第三章 夜行" << true;
        QTest::newRow("mention") << "他翻到第三章的时候，忽然停住了。" << false;
    }

    void recognizes_chapter_titles()
    {
        QFETCH(QString, line);
        QFETCH(bool, is_title);
        const QString text = "第二章 前一章\n" + kSentence.repeated(5) + line + "\n" + kSentence.repeated(5);
        QCOMPARE(titles(text).contains(line.trimmed()), is_title);
    }

    void keeps_text_before_first_chapter()
    {
        const auto chapters = parser::parse_chapters("内容简介\n第一章 开始\n正文\n", parser::default_chapter_regex());
        QCOMPARE(chapters.size(), 2);
        QCOMPARE(chapters[0].offset, 0);
        QCOMPARE(chapters[1].title, QString("第一章 开始"));
    }

    void drops_repeated_title() { QCOMPARE(titles("第一章 开始\n\n第一章 开始\n正文\n"), QStringList({"第一章 开始"})); }

    void falls_back_to_single_chapter()
    {
        QCOMPARE(titles("没有章节的短文").size(), 1);
        QCOMPARE(titles("").size(), 0);
    }

    void survives_pathological_regex() { QCOMPARE(titles(QString("abc\n").repeated(2000), "(a|.)*(b|.)*zzz").size(), 1); }

    void validates_regex()
    {
        QVERIFY(!parser::chapter_regex_error("第(").isEmpty());
        QVERIFY(!parser::chapter_regex_error("").isEmpty());
        QVERIFY(parser::chapter_regex_error("^Chapter \\d+").isEmpty());
        QVERIFY(parser::chapter_regex_error(parser::default_chapter_regex()).isEmpty());
    }

    void converts_legacy_progress()
    {
        // 旧规则不认识"零"，第一百零一章并入第一百章，所以第一百一十章的旧序号是 1。
        const QString text = "简介\n第一百章 甲\n" + kSentence.repeated(10) + "第一百零一章 乙\n" + kSentence.repeated(10) + "第一百一十章 丙\n" +
                             kSentence.repeated(10);
        const qsizetype chapter_start = text.indexOf("第一百一十章");
        const qsizetype offset = parser::legacy_progress_offset(text, "UTF-8", {parser::legacy_default_chapter_regex(), 1, 0.5});
        QCOMPARE(offset, chapter_start + ((text.size() - chapter_start) / 2));
    }
};

QTEST_GUILESS_MAIN(test_text)
#include "test_text.moc"
