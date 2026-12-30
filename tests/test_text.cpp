#include <QCryptographicHash>
#include <QStringEncoder>
#include <QTemporaryDir>
#include <QTemporaryFile>
#include <QtTest>
#include <boost/locale.hpp>

#include "src/encoding/encoding_detector.h"
#include "src/encoding/file_name_repair.h"
#include "src/encoding/text_loader.h"
#include "src/parser/chapter_parser.h"
#include "src/parser/excerpt.h"
#include "src/parser/legacy_progress.h"

using namespace txtreader;

// 与 text_loader.cpp 的块大小一致，测试据此让内容跨块。
static constexpr qsizetype kBlockSize = 512 * 1024;

static QByteArray encode(const QString& text, const char* encoding)
{
    return QByteArray::fromStdString(boost::locale::conv::from_utf(text.toStdString(), encoding));
}

static bool write_file(const QString& path, const QByteArray& bytes)
{
    QFile file(path);
    return file.open(QIODevice::WriteOnly) && file.write(bytes) == bytes.size() && file.flush();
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
        QTest::newRow("utf-32le") << QByteArray("\xFF\xFE\x00\x00", 4) << QByteArray("UTF-32LE");
        QTest::newRow("utf-32be") << QByteArray("\x00\x00\xFE\xFF", 4) << QByteArray("UTF-32BE");
    }

    void decodes_common_encodings()
    {
        QFETCH(QByteArray, prefix);
        QFETCH(QByteArray, encoding);
        const QString text = "第一章 開始\n" + kSentence.repeated(30) + "第二章 繼續\n" + kSentence.repeated(30);
        const auto loaded = encoding::decode_text(prefix + encode(text, encoding.constData()));
        if (!prefix.isEmpty())
        {
            QCOMPARE(QByteArray::fromStdString(loaded.encoding), encoding);
        }
        QCOMPARE(loaded.text, text);
        QCOMPARE(titles(loaded.text), QStringList({"第一章 開始", "第二章 繼續"}));
    }

    void detects_short_text_data()
    {
        QTest::addColumn<QString>("text");
        QTest::addColumn<QByteArray>("encoding");
        QTest::newRow("japanese") << "こんにちは世界" << QByteArray("EUC-JP");
        QTest::newRow("korean") << "안녕하세요 오늘은 날씨가 참 좋아요." << QByteArray("UHC");
        QTest::newRow("gbk") << "你好" << QByteArray("GB18030");
        QTest::newRow("gbk punctuation") << "你好，世界" << QByteArray("GB18030");
        QTest::newRow("gbk header") << (QString(5000, '=') + "第一章 夜色") << QByteArray("GB18030");
        QTest::newRow("big5") << "繁體中文" << QByteArray("BIG5");
        QTest::newRow("big5 header") << (QString(5000, '=') + "書本") << QByteArray("BIG5");
        QTest::newRow("utf16le no bom") << "第一章 阅读\n第二章 书页\n" << QByteArray("UTF-16LE");
        QTest::newRow("utf16be no bom") << "第一章 阅读\n第二章 书页\n" << QByteArray("UTF-16BE");
        QTest::newRow("utf16le single separator") << "第一章 你好" << QByteArray("UTF-16LE");
        QTest::newRow("utf16be single separator") << "正文\n" << QByteArray("UTF-16BE");
        QTest::newRow("utf16le ascii") << "Chapter 1" << QByteArray("UTF-16LE");
        QTest::newRow("utf16be ascii") << "Chapter 1" << QByteArray("UTF-16BE");
    }

    void detects_short_text()
    {
        QFETCH(QString, text);
        QFETCH(QByteArray, encoding);
        QCOMPARE(encoding::decode_text(encode(text, encoding.constData())).text, text);
    }

    void rejects_empty_binary_and_oversized_files()
    {
        QTemporaryFile file;
        QVERIFY(file.open());
        for (const auto& bytes :
             {QByteArray(), QByteArray(" \t\n "), QByteArrayLiteral("开头\0正文\n"), QByteArrayLiteral("\0\0raw"), QByteArrayLiteral("abc\0def\0")})
        {
            QVERIFY(file.resize(0));
            QCOMPARE(file.write(bytes), bytes.size());
            QVERIFY(file.flush());
            const auto loaded = encoding::load_text_file(file.fileName());
            QVERIFY(!loaded.error.isEmpty());
            QVERIFY(loaded.text.isEmpty());
        }
        QVERIFY(file.resize(128 * 1024 * 1024 + 1));
        QVERIFY(encoding::load_text_file(file.fileName()).error.contains("128 MiB"));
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
        const QString text = encoding == "UHC"
                                 ? QString("제1장 시작\n밤이 깊어지고 산바람이 대나무 숲을 스쳐 지나갔다. 똠방각하 펲시콜라\n").repeated(30)
                                 : kSentence.repeated(30);
        QCOMPARE(encoding::decode_text(encode(text, encoding.constData()) + damage).text, text);
    }

    void damaged_character_does_not_garble_the_rest_data()
    {
        QTest::addColumn<QByteArray>("encoding");
        QTest::addColumn<QByteArray>("bom");
        QTest::addColumn<QByteArray>("damage");
        QTest::newRow("utf-16le") << QByteArray("UTF-16LE") << QByteArray("\xFF\xFE") << QByteArray("\x00\xD8", 2);
        QTest::newRow("utf-16be") << QByteArray("UTF-16BE") << QByteArray("\xFE\xFF") << QByteArray("\xDC\x00", 2);
        QTest::newRow("utf-32le") << QByteArray("UTF-32LE") << QByteArray("\xFF\xFE\x00\x00", 4) << QByteArray("\x00\x00\x11\x00", 4);
    }

    void damaged_character_does_not_garble_the_rest()
    {
        QFETCH(QByteArray, encoding);
        QFETCH(QByteArray, bom);
        QFETCH(QByteArray, damage);
        const QByteArray sentence = encode(kSentence, encoding.constData());
        QCOMPARE(encoding::decode_text(bom + sentence + damage + sentence).text, kSentence + kSentence);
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

    void preserves_utf8_across_mixed_newlines()
    {
        const QString line = QStringLiteral("第一章 江上夜航 🛶");
        const auto loaded = encoding::decode_text((line + "\r\n" + line + "\r" + line + "\n").toUtf8());
        QCOMPARE(loaded.text, (line + "\n").repeated(3));
        QCOMPARE(QByteArray::fromStdString(loaded.encoding), QByteArray("UTF-8"));
    }

    void decodes_large_utf8_text()
    {
        const QString text = QString(5000, '=') + kSentence.repeated(20000) + QStringLiteral("𠀀\0尾\uFEFF🛶");
        const auto detected = encoding::detect_encoding(text.toUtf8());
        QCOMPARE(QByteArray::fromStdString(detected.name), QByteArray("UTF-8"));
        QCOMPARE(detected.decoded, text);
    }

    void loads_large_utf8_files_data()
    {
        QTest::addColumn<QByteArray>("prefix");
        QTest::addColumn<QString>("middle");
        QTest::newRow("split emoji") << QByteArray() << QStringLiteral("🛶");
        QTest::newRow("split han with bom") << QByteArray("\xEF\xBB\xBF") << QStringLiteral("夜");
        QTest::newRow("interior bom") << QByteArray() << QStringLiteral("\uFEFF");
        QTest::newRow("split newline") << QByteArray("\xEF\xBB\xBF") << QStringLiteral("\r\n");
    }

    void loads_large_utf8_files()
    {
        QFETCH(QByteArray, prefix);
        QFETCH(QString, middle);
        const QString start = "序" + QString(kBlockSize - 3 - prefix.size() - 1, '=');
        const QString end = kSentence.repeated(30000);
        const QByteArray bytes = prefix + (start + middle + end).toUtf8();
        QTemporaryFile file;
        QVERIFY(file.open());
        QCOMPARE(file.write(bytes), bytes.size());
        QVERIFY(file.flush());
        const auto loaded = encoding::load_text_file(file.fileName());
        QVERIFY(loaded.error.isEmpty());
        QCOMPARE(QByteArray::fromStdString(loaded.encoding), QByteArray("UTF-8"));
        QCOMPARE(loaded.text, start + (middle == "\r\n" ? QStringLiteral("\n") : middle) + end);
    }

    void large_utf8_keeps_order_boundaries_and_progress_identity()
    {
        const QString start = QStringLiteral("序") + QString(kBlockSize - 7, '=');
        const QString text = start + QStringLiteral("🛶\r\n江面\uFEFF月色\r落日\n").repeated(350000);
        const QByteArray bytes = "\xEF\xBB\xBF" + text.toUtf8();
        QTemporaryDir directory;
        const QString path = directory.filePath("utf8.txt");
        QVERIFY(write_file(path, bytes));
        const auto loaded = encoding::load_text_file(path, false, {}, true);
        const auto expected = QString(text).replace("\r\n", "\n").replace('\r', '\n');
        QCOMPARE(loaded.text, expected);
        QVERIFY(loaded.hasher);
        QCOMPARE(loaded.hasher->finish(loaded.text, false), encoding::text_hasher().finish(expected, false));
        QVERIFY(encoding::load_text_file(path, false, loaded.text).change == encoding::text_change::unchanged);

        const auto damaged = bytes + "\xF0\x9F";
        QVERIFY(write_file(path, damaged));
        QCOMPARE(encoding::load_text_file(path).text, encoding::decode_text(damaged).text);
    }

    void parallel_utf8_keeps_split_newlines_and_rejects_embedded_nulls()
    {
        QTemporaryDir dir;
        const auto path = dir.filePath("split.txt");
        const auto body = kSentence.repeated(110000).toUtf8();
        const auto prefix = QByteArray("首") + QByteArray(kBlockSize - 5, 'a');
        auto bytes = prefix + "\r\n" + body;
        QVERIFY(write_file(path, bytes));
        const auto expected = QString::fromUtf8(prefix + "\n" + body);
        QCOMPARE(encoding::load_text_file(path).text, expected);
        QVERIFY(encoding::load_text_file(path, false, expected).change == encoding::text_change::unchanged);
        bytes.append('\0');
        QVERIFY(write_file(path, bytes));
        QVERIFY(!encoding::load_text_file(path).error.isEmpty());
    }

    void preserves_mixed_text_across_multiple_utf8_blocks()
    {
        const QString latin(3 * 1024 * 1024, 'a');
        const QString han = QStringLiteral("江面🛶").repeated(500000);
        const QString text = han + "\r\n" + latin + "\r" + han + "\n" + latin;
        QTemporaryFile file;
        QVERIFY(file.open());
        const auto bytes = text.toUtf8();
        QCOMPARE(file.write(bytes), bytes.size());
        QVERIFY(file.flush());

        const auto loaded = encoding::load_text_file(file.fileName());
        QVERIFY(loaded.error.isEmpty());
        QCOMPARE(loaded.text, han + "\n" + latin + "\n" + han + "\n" + latin);
    }

    void falls_back_after_damaged_utf8_tail()
    {
        const QByteArray body = kSentence.toUtf8().repeated(30000);
        for (const auto& bytes : {body + "\xE4\xB8", "\xEF\xBB\xBF" + body + "\xF0\x9F", encode(kSentence.repeated(50000), "GB18030")})
        {
            QTemporaryFile file;
            QVERIFY(file.open());
            QCOMPARE(file.write(bytes), bytes.size());
            QVERIFY(file.flush());
            const auto loaded = encoding::load_text_file(file.fileName());
            const auto expected = encoding::decode_text(bytes);
            QVERIFY(loaded.error.isEmpty());
            QCOMPARE(loaded.encoding, expected.encoding);
            QCOMPARE(loaded.text, expected.text);
        }
    }

    void rejects_invalid_utf8_after_large_valid_prefix()
    {
        const QByteArray prefix = kSentence.toUtf8().repeated(20000);
        for (const auto& tail : {QByteArray("\xE4\xB8"), QByteArray("\xED\xA0\x80"), QByteArray("\xC0\xAF")})
        {
            QVERIFY(encoding::detect_encoding(prefix + tail).decoded.isNull());
        }
    }

    void falls_back_to_gb18030_for_large_text()
    {
        const QString text = kSentence.repeated(24000);
        QCOMPARE(encoding::decode_text(encode(text, "GB18030")).text, text);
    }

    void block_loading_matches_whole_decoding_data()
    {
        QTest::addColumn<QByteArray>("prefix");
        QTest::addColumn<QByteArray>("encoding");
        QTest::addColumn<QByteArray>("middle");
        const QByteArray utf8_bom("\xEF\xBB\xBF");
        QTest::newRow("utf-8 cr crlf") << QByteArray() << QByteArray("UTF-8") << QByteArray("\r\r\n\n");
        QTest::newRow("utf-8 damaged after bom") << utf8_bom << QByteArray("UTF-8") << QByteArray("\xF0\x9F\x9B\r\n");
        QTest::newRow("utf-8 stray continuations after bom") << utf8_bom << QByteArray("UTF-8") << QByteArray("\x80\x80\x80\x80\x80");
        QTest::newRow("gb18030 four bytes") << QByteArray() << QByteArray("GB18030") << encode("𠀀\r\n", "GB18030");
        QTest::newRow("gb18030 damaged") << QByteArray() << QByteArray("GB18030") << QByteArray("\xFF\x81\x30\r\n");
        QTest::newRow("big5 newline") << QByteArray() << QByteArray("BIG5") << QByteArray("\r\n");
        QTest::newRow("utf-16le surrogates") << QByteArray("\xFF\xFE") << QByteArray("UTF-16LE") << encode("🛶\r\n", "UTF-16LE");
        QTest::newRow("utf-16be surrogates") << QByteArray("\xFE\xFF") << QByteArray("UTF-16BE") << encode("🛶\r\n", "UTF-16BE");
        QTest::newRow("utf-16be lone surrogate") << QByteArray("\xFE\xFF") << QByteArray("UTF-16BE") << QByteArray("\xD8\0\0\r", 4);
        QTest::newRow("utf-16le lone surrogate") << QByteArray("\xFF\xFE") << QByteArray("UTF-16LE") << QByteArray("\x00\xDC\r\0", 4);
    }

    // 让 middle 的每个位置都落在第一个块边界上。
    void block_loading_matches_whole_decoding()
    {
        QFETCH(QByteArray, prefix);
        QFETCH(QByteArray, encoding);
        QFETCH(QByteArray, middle);
        const qsizetype unit = encoding.startsWith("UTF-16") ? 2 : 1;
        const QByteArray filler = encode("=", encoding.constData());
        const QByteArray opening = prefix + encode(kSentence.repeated(1000), encoding.constData());
        const QByteArray ending = encode("\r\n" + kSentence.repeated(1000), encoding.constData());
        QTemporaryDir directory;
        QVERIFY(directory.isValid());
        QVERIFY(opening.size() + middle.size() < kBlockSize);
        for (qsizetype split = 0; split <= middle.size(); split += unit)
        {
            const QByteArray padding = filler.repeated((kBlockSize - split - opening.size()) / unit);
            const QByteArray bytes = opening + padding + middle + ending;
            const QString path = directory.filePath("novel.txt");
            QVERIFY(write_file(path, bytes));
            const auto loaded = encoding::load_text_file(path);
            const auto expected = encoding::decode_text(bytes);
            QVERIFY(loaded.error.isEmpty());
            QCOMPARE(loaded.encoding, expected.encoding);
            QVERIFY2(loaded.text == expected.text, qPrintable(QString("split %1").arg(split)));
        }
    }

    void reopens_files_against_previous_text_data()
    {
        QTest::addColumn<QByteArray>("bytes");
        const QString body = kSentence.repeated(50000);
        const QString crlf = QString(body).replace("\n", "\r\n");
        QTest::newRow("small gb18030") << encode(crlf.left(3000), "GB18030");
        QTest::newRow("utf-8") << body.toUtf8();
        QTest::newRow("utf-8 bom crlf") << "\xEF\xBB\xBF" + crlf.toUtf8();
        QTest::newRow("utf-8 mixed newlines") << (body + crlf + QString(crlf).replace("\r\n", "\r")).toUtf8();
        QTest::newRow("gb18030 crlf") << encode(crlf, "GB18030");
        QTest::newRow("big5 crlf") << encode(crlf, "BIG5");
        QTest::newRow("utf-16le crlf") << "\xFF\xFE" + encode(crlf, "UTF-16LE");
        QTest::newRow("utf-16be crlf") << "\xFE\xFF" + encode(crlf, "UTF-16BE");
        QTest::newRow("ascii crlf") << QByteArray("plain text line\r\n").repeated(200000);
        // 首块留下末尾一个字节，\r 与 \n 正好分在两块。
        QTest::newRow("crlf across blocks") << "文" + QByteArray(kBlockSize - 5, 'a') + "\r\n\n\n";
        QTest::newRow("utf-8 double bom") << "\xEF\xBB\xBF\xEF\xBB\xBF" + body.toUtf8();
    }

    void reopens_files_against_previous_text()
    {
        QFETCH(QByteArray, bytes);
        QTemporaryDir directory;
        QVERIFY(directory.isValid());
        const QString path = directory.filePath("novel.txt");
        QVERIFY(write_file(path, bytes));
        const QString text = encoding::load_text_file(path).text;
        QCOMPARE(text, encoding::decode_text(bytes).text);

        const auto reopened = encoding::load_text_file(path, false, text);
        QVERIFY(reopened.change == encoding::text_change::unchanged);
        QCOMPARE(reopened.text, text);

        // 相当于文件在开头、中间、末尾被改写，以及增长和截短。
        QStringList outdated = {text.chopped(1), text + "尾", text + "\n", text.left(text.size() / 2)};
        for (const qsizetype position : {qsizetype(0), text.size() / 2, text.size() - 1})
        {
            outdated.append(QString(text).replace(position, 1, "改"));
        }
        for (const auto& previous : outdated)
        {
            const auto loaded = encoding::load_text_file(path, false, previous);
            QVERIFY(loaded.change != encoding::text_change::unchanged);
            QCOMPARE(loaded.encoding, reopened.encoding);
            QVERIFY(loaded.text == text);
        }
    }

    void reopening_updated_utf8_preserves_snapshots_and_progress_identity()
    {
        QTemporaryDir dir;
        const auto path = dir.filePath("updated.txt");
        const auto original = kSentence.repeated(120000);
        for (const auto& text : {original + QStringLiteral("新章🛶\n"), QString(original).replace(0, 1, "改"), original.chopped(1000)})
        {
            QVERIFY(write_file(path, text.toUtf8()));
            const auto id = encoding::text_hasher().finish(text, false);
            for (bool shared : {false, true})
            {
                QString previous = original;
                if (!shared)
                {
                    previous.detach();
                }
                const auto loaded = encoding::load_text_file(path, false, std::move(previous), true);
                QCOMPARE(loaded.change, text.startsWith(original) ? encoding::text_change::appended : encoding::text_change::replaced);
                QCOMPARE(loaded.text, text);
                QCOMPARE((loaded.hasher ? loaded.hasher->finish(loaded.text, false) : encoding::text_hasher().finish(loaded.text, false)), id);
                QCOMPARE(original.size(), kSentence.size() * 120000);
                QVERIFY(original.startsWith(kSentence));
            }
        }
    }

    void content_id_survives_repeated_reads_and_append()
    {
        const QString large = kSentence.repeated(50000);
        for (QString text : {kSentence, large})
        {
            encoding::text_hasher hasher;
            for (const auto& suffix : {QString(), large, QStringLiteral("新章🌊")})
            {
                text += suffix;
                const auto raw = QByteArray::fromRawData(reinterpret_cast<const char*>(text.constData()), text.size() * qsizetype{sizeof(QChar)});
                const auto expected = QCryptographicHash::hash(raw, QCryptographicHash::Sha1);
                QCOMPARE(hasher.finish(text, false), expected);
                QCOMPARE(hasher.finish(text, false), expected);
            }
        }
    }

    void hashes_text_while_loading_data()
    {
        QTest::addColumn<QByteArray>("bytes");
        const QString body = kSentence.repeated(12 * 1024 * 1024 / kSentence.size());
        const QByteArray utf8 = body.toUtf8();
        QTest::newRow("small") << kSentence.toUtf8();
        QTest::newRow("one block") << QByteArray(kBlockSize, 'a');
        QTest::newRow("just over one block") << QByteArray(kBlockSize + 1, 'a');
        QTest::newRow("whole hash blocks") << QByteArray(8 * 1024 * 1024, 'a');
        QTest::newRow("utf-8") << utf8;
        QTest::newRow("utf-8 crlf") << QByteArray(utf8).replace("\n", "\r\n");
        // 读到末尾才发现不合法，已算的部分必须作废。
        QTest::newRow("utf-8 with invalid tail") << utf8 + "\xFF\xFE\xFF" + kSentence.toUtf8();
        QTest::newRow("bom utf-8 with invalid tail") << "\xEF\xBB\xBF" + utf8 + "\xFF";
        QTest::newRow("ascii then gb18030") << QByteArray(12 * 1024 * 1024, 'a') + encode(kSentence.repeated(1000), "GB18030");
        QTest::newRow("utf-16le") << "\xFF\xFE" + encode(body, "UTF-16LE");
    }

    void hashes_text_while_loading()
    {
        QFETCH(QByteArray, bytes);
        QTemporaryDir directory;
        QVERIFY(directory.isValid());
        const QString path = directory.filePath("novel.txt");
        QVERIFY(write_file(path, bytes));
        const QString text = encoding::decode_text(bytes).text;
        const auto raw = QByteArray::fromRawData(reinterpret_cast<const char*>(text.constData()), text.size() * qsizetype{sizeof(QChar)});
        const QByteArray expected = QCryptographicHash::hash(raw, QCryptographicHash::Sha1);
        QVERIFY(!encoding::load_text_file(path).hasher);
        QCOMPARE(encoding::text_hasher().finish(text, false), expected);
        QVERIFY(encoding::text_hasher().finish(text, true).isEmpty());
        // 旧正文从头、中途不一致，或完全一致。
        for (const auto& previous : {QString(), "改" + text, text.chopped(1) + "改", text})
        {
            const auto loaded = encoding::load_text_file(path, false, previous, true);
            QVERIFY(loaded.text == text);
            QCOMPARE(loaded.change == encoding::text_change::unchanged, previous == text);
            // 旧正文不一致后又换编码重读时，也会从头计算。
            QVERIFY(loaded.hasher || !previous.isEmpty() || bytes.size() <= kBlockSize);
            if (loaded.hasher)
            {
                QCOMPARE(loaded.hasher->finish(loaded.text, false), expected);
            }
        }
    }

    void rejects_null_after_first_block()
    {
        QTemporaryDir directory;
        QVERIFY(directory.isValid());
        const QString path = directory.filePath("novel.txt");
        const QString text = kSentence.repeated(50000);
        for (const char* name : {"UTF-8", "GB18030"})
        {
            QVERIFY(write_file(path, encode(text, name) + QByteArray(1, '\0')));
            for (const auto& previous : {QString(), text})
            {
                const auto loaded = encoding::load_text_file(path, false, previous);
                QVERIFY(!loaded.error.isEmpty());
                QVERIFY(loaded.text.isEmpty());
            }
        }
    }

    void cancelled_loading_returns_nothing()
    {
        QTemporaryDir directory;
        QVERIFY(directory.isValid());
        const QString path = directory.filePath("novel.txt");
        const QString text = kSentence.repeated(50000);
        for (const char* name : {"UTF-8", "GB18030"})
        {
            QVERIFY(write_file(path, encode(text, name)));
            const auto loaded = encoding::load_text_file(path, true, text);
            QVERIFY(loaded.text.isEmpty());
            QVERIFY(loaded.error.isEmpty());
            QVERIFY(loaded.change != encoding::text_change::unchanged);
        }
    }

    void normalizes_newlines()
    {
        QCOMPARE(encoding::decode_text("a\r\nb\rc\n").text, QString("a\nb\nc\n"));
        QCOMPARE(encoding::decode_text("\r\r\n\r\n\n尾\r").text, QStringLiteral("\n\n\n\n尾\n"));
        QCOMPARE(encoding::decode_text(QByteArrayLiteral("甲\r\n\0乙\r\n丙")).text, QStringLiteral("甲\n\0乙\n丙"));
    }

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
        QTest::newRow("max prefix with surrogate pairs") << QStringLiteral("𠀀").repeated(30) + "】第三章 夜行" << true;
        QTest::newRow("prefix too long") << QStringLiteral("山").repeated(31) + "】第三章 夜行" << false;
        QTest::newRow("deeply indented episode") << QStringLiteral("　").repeated(50) + "第三回 夜行" << true;
        QTest::newRow("deeply indented prologue") << QStringLiteral("　").repeated(50) + "序章" << true;
        QTest::newRow("mention") << "他翻到第三章的时候，忽然停住了。" << false;
    }

    void recognizes_chapter_titles()
    {
        QFETCH(QString, line);
        QFETCH(bool, is_title);
        const QString text = "第二章 前一章\n" + kSentence.repeated(5) + line + "\n" + kSentence.repeated(5);
        QCOMPARE(titles(text).contains(line.trimmed()), is_title);
    }

    void cancelled_parsing_does_not_return_a_fallback_chapter()
    {
        const QString text = QStringLiteral("第一章 开始\n正文");
        QVERIFY(parser::parse_chapters(text, parser::default_chapter_regex(), true).isEmpty());
        QVERIFY(parser::parse_chapters(text, "^第一章", true).isEmpty());
    }

    void keeps_special_headings_after_indented_body_text()
    {
        const QString body = QStringLiteral("　　正文里提到山间的故事。\n").repeated(20);
        const QStringList labels = {"序章", "楔子", "引子", "尾声", "终章", "后记", "番外篇三"};
        QString text;
        for (const auto& label : labels)
        {
            text += QStringLiteral("\t　 ") + label + "\n" + body;
        }
        QCOMPARE(titles(text), labels);
    }

    void default_rule_scan_matches_the_regex_data()
    {
        QTest::addColumn<QString>("line");
        const QString han = QStringLiteral("山");
        const QString wide = QStringLiteral("𠀀");
        const QStringList lines = {
            han.repeated(30) + " 第1章 甲",
            han.repeated(31) + " 第1章 甲",
            wide.repeated(30) + "】第１章",
            wide.repeated(31) + "】第１章",
            "第一卷 第二章 甲",
            "他说第二章 甲",
            "第第二章 甲",
            "第章",
            "第二",
            "卷\r 第1章 甲",
            "第1章 甲\r乙",
            "\r第1章 甲",
            "第一回",
            "　第一回：甲\r乙",
            "第一回\r",
            "第一回合",
            "第回",
            "番外",
            "番外篇十二 " + wide.repeated(30),
            "番外篇十二 " + wide.repeated(31),
            "番外1234",
            "番外的故事",
            "番外\r",
            "序章：甲",
            "序言",
            " \t　",
        };
        for (const auto& line : lines)
        {
            QTest::newRow(qPrintable(line)) << line;
        }
    }

    void default_rule_scan_matches_the_regex()
    {
        QFETCH(QString, line);
        const QRegularExpression rule(parser::default_chapter_regex(), QRegularExpression::MultilineOption);
        const auto match = rule.match(line);
        const QString body = QStringLiteral("江上的风吹过竹林。\n").repeated(40);
        const auto chapters = parser::parse_chapters(body + line + "\n" + body, parser::default_chapter_regex());
        // 行首不是标题时，行内的章节号仍可能当作粘连标题，位置不在行首。
        const bool found = chapters.size() == 2 && chapters[1].offset == body.size();
        QCOMPARE(found, match.hasMatch());
        if (found)
        {
            QCOMPARE(chapters[1].title, match.captured(0).trimmed());
        }
    }

    void default_rule_ignores_text_with_broken_surrogates()
    {
        const QString text = QStringLiteral("第1章 甲\n正文\n");
        for (const qsizetype length : {0, 4095, 4096, 8191})
        {
            const QString padding(length, u'山');
            QCOMPARE(titles(text + padding + QChar(0xd840)), QStringList({"[全文]"}));
            QCOMPARE(titles(text + padding + QChar(0xdc00) + "山"), QStringList({"[全文]"}));
            QCOMPARE(titles(text + padding + QStringLiteral("𠀀")), QStringList({"第1章 甲"}));
        }
    }

    void keeps_text_before_first_chapter()
    {
        const auto chapters = parser::parse_chapters("内容简介\n第一章 开始\n正文\n", parser::default_chapter_regex());
        QCOMPARE(chapters.size(), 2);
        QCOMPARE(chapters[0].offset, 0);
        QCOMPARE(chapters[1].title, QString("第一章 开始"));
    }

    void drops_repeated_title() { QCOMPARE(titles("第一章 开始\n\n第一章 开始\n正文\n"), QStringList({"第一章 开始"})); }

    void custom_rules_match_the_whole_text()
    {
        const QString text = "前言🌊 卷1 正文 卷2 正文";
        const auto chapters = parser::parse_chapters(text, "卷[0-9]+");
        QCOMPARE(chapters.size(), 3);
        QCOMPARE(chapters[0].title, QString("[前言]"));
        QCOMPARE(chapters[1].offset, text.indexOf("卷1"));
        QCOMPARE(chapters[2].offset, text.indexOf("卷2"));
        QCOMPARE(titles("卷一\n开端\n正文\n卷二\n结尾\n后记", "^卷.\\n.+$"), QStringList({"卷一\n开端", "卷二\n结尾"}));
        QCOMPARE(titles("卷一 开篇\n卷二 尾声\n", "^卷.(?= )"), QStringList({"卷一", "卷二"}));
        QCOMPARE(titles("卷 一\n卷   一\n第一章 风\n第一章 雪\n第二章 云", "^.+$"), QStringList({"卷 一", "第一章 风", "第二章 云"}));
    }

    void recovers_longest_sequence_in_each_numbered_gap()
    {
        const QString text = "第1章 甲\n见第7章\n见第1章。正文第2章 乙\n正文第3章 丙\n第8章 丁\n见第19章\n正文第9章 戊\n正文第10章 己\n";
        QCOMPARE(titles(text), QStringList({"第1章 甲", "第2章 乙", "第3章 丙", "第8章 丁", "第9章 戊", "第10章 己"}));
    }

    void finds_headings_glued_to_previous_paragraph()
    {
        const QString text = "第1章一枚玉佩\n正文\n躺在他的掌第2章意外认主\n正文\n　　第3章偷盗灵谷\n至少要救出父第4章种植！\n正文第5章收获\n正文\n";
        QCOMPARE(titles(text), QStringList({"第1章一枚玉佩", "第2章意外认主", "第3章偷盗灵谷", "第4章种植！", "第5章收获"}));
        const auto chapters = parser::parse_chapters(text, parser::default_chapter_regex());
        QCOMPARE(chapters[1].offset, text.indexOf("第2章"));
    }

    void recovers_glued_headings_after_consecutive_chapters()
    {
        const QString text = "第一章 甲\n" + body() + "【卷一】第２章 乙\n" + body() + "江上🌅第三章 丙\n" + body() + "第4章 丁\n" + body() +
                             "船靠岸第5章 戊\n";
        const auto chapters = parser::parse_chapters(text, parser::default_chapter_regex());
        QCOMPARE(chapters.size(), 5);
        QCOMPARE(chapters[2].offset, text.indexOf("第三章"));
        QCOMPARE(chapters.last().offset, text.indexOf("第5章"));
    }

    void recovers_glued_heading_before_first_numbered_line()
    {
        const QString text = "前文第一章 甲\n" + body() + "第二章 乙\n" + body() + "第三章 丙\n" + body();
        QCOMPARE(titles(text), QStringList({"[前言]", "第一章 甲", "第二章 乙", "第三章 丙"}));
    }

    void finds_glued_headings_with_chinese_numbers()
    {
        QCOMPARE(titles("第九十九章 甲\n正文第一百章 乙\n正文第一百零一章 丙\n正文第一百一十章 丁\n第一百一十一章 戊\n"),
                 QStringList({"第九十九章 甲", "第一百章 乙", "第一百零一章 丙", "第一百一十章 丁", "第一百一十一章 戊"}));
    }

    void indented_heading_line_is_one_chapter()
    {
        const QString heading = "第1章 " + QString("甲").repeated(31) + "第2章";
        QCOMPARE(titles(QString(10, ' ') + heading + "\n" + body() + "第3章 丙\n" + body()), QStringList({heading, "第3章 丙"}));
    }

    void ignores_chapters_mentioned_in_text_data()
    {
        QTest::addColumn<QString>("mention");
        QTest::newRow("earlier chapter") << "他想起了第1章\n";
        QTest::newRow("far ahead") << "作者说要写到第900章\n";
        QTest::newRow("already has its own line") << "请看第3章\n";
        QTest::newRow("end of a sentence") << "他准备注解第5章。\n";
        QTest::newRow("middle of a long line") << "他翻到第3章，" + QString("看了又看").repeated(10) + "\n";
    }

    void ignores_chapters_mentioned_in_text()
    {
        QFETCH(QString, mention);
        const QString text = "第1章 甲\n" + body() + "第2章 乙\n" + body() + mention + "第3章 丙\n" + body() + "第4章 丁\n" + body() + mention;
        QCOMPARE(titles(text), QStringList({"第1章 甲", "第2章 乙", "第3章 丙", "第4章 丁"}));
    }

    static QString body() { return kSentence.repeated(40); }

    void headings_with_little_text_between_are_one_chapter_data()
    {
        QTest::addColumn<QString>("between");
        QTest::newRow("note before heading") << "第二章到，求月票！\n（未完待续）\n第12章 丙\n";
        QTest::newRow("note after heading") << "第12章 丙\n第三章完毕。\n";
        QTest::newRow("repeated heading") << "第12章 丙\n" + kSentence.repeated(3) + "第12章丙\n";
        QTest::newRow("several notes") << "第一章到。\n第二章到。\n第12章 丙\n第三章稍后。\n";
    }

    void headings_with_little_text_between_are_one_chapter()
    {
        QFETCH(QString, between);
        const QString text = "第8章 子\n" + body() + "第9章 丑\n" + body() + "第10章 甲\n" + body() + "第11章 乙\n" + body() + between + body() +
                             "第13章 丁\n" + body() + "第14章 戊\n" + body() + "第15章 己\n" + body();
        QCOMPARE(titles(text), QStringList({"第8章 子", "第9章 丑", "第10章 甲", "第11章 乙", "第12章 丙", "第13章 丁", "第14章 戊", "第15章 己"}));
        const auto chapters = parser::parse_chapters(text, parser::default_chapter_regex());
        QCOMPARE(chapters[4].offset, text.indexOf("第12章"));
    }

    void table_of_contents_is_not_split_into_chapters()
    {
        const QString contents = "第1章 甲\n第2章 乙\n第3章 丙\n";
        const QString text = "目录\n" + contents + "第1章 甲\n" + body() + "第2章 乙\n" + body() + "第3章 丙\n" + body();
        QCOMPARE(titles(text), QStringList({"[前言]", "第1章 甲", "第2章 乙", "第3章 丙"}));
        QCOMPARE(parser::parse_chapters(text, parser::default_chapter_regex())[1].offset, text.lastIndexOf("第1章"));
    }

    void counts_visible_characters_at_short_chapter_boundary()
    {
        const auto chapters = [](int first_length)
        {
            const QString text = "第1章 甲\n" + QString(first_length, u'字') + "\n第2章 乙\n" + QStringLiteral("字　").repeated(199) +
                                 "\n第3章 丙\n" + QStringLiteral("字　").repeated(200) + "\n第4章 丁\n" + QString(800, u'字');
            return titles(text);
        };
        QCOMPARE(chapters(2000), QStringList({"第1章 甲", "第2章 乙", "第3章 丙", "第4章 丁"}));
        QCOMPARE(chapters(2001), QStringList({"第1章 甲", "第3章 丙", "第4章 丁"}));
        QCOMPARE(chapters(4000), QStringList({"第1章 甲", "第3章 丙", "第4章 丁"}));
    }

    void book_of_short_chapters_is_not_merged()
    {
        QString text;
        for (int i = 1; i <= 20; ++i)
        {
            text += QString("第%1章 笑话\n").arg(i) + kSentence;
        }
        QCOMPARE(titles(text).size(), 20);
    }

    void custom_regex_is_not_extended() { QCOMPARE(titles("第1章 甲\n正文第2章 乙\n正文\n第3章 丙\n", "^第[0-9]+章.*").size(), 2); }

    void recognizes_other_heading_styles()
    {
        QCOMPARE(titles("楔子\n正文\n第一回 宴桃园豪杰三结义\n正文\n第二回：张翼德怒鞭督邮\n正文\n尾声\n正文\n番外二 婚后\n正文\n番外篇：归来\n"),
                 QStringList({"楔子", "第一回 宴桃园豪杰三结义", "第二回：张翼德怒鞭督邮", "尾声", "番外二 婚后", "番外篇：归来"}));
        QCOMPARE(titles("第一章 甲\n第一回合他就输了\n番外的故事以后再说\n尾声渐渐远去\n第二章 乙\n").size(), 2);
    }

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

    void excerpt_stays_on_one_line()
    {
        const QString text = "第一行\n　　他握紧了手中的长剑\n第三行";
        const qsizetype sword = text.indexOf("长剑");
        QCOMPARE(parser::excerpt(text, sword), QString("长剑"));
        QCOMPARE(parser::excerpt(text, sword, 3), QString("手中的长剑"));
        QCOMPARE(parser::excerpt(text, sword, 100), QString("他握紧了手中的长剑"));
        QCOMPARE(parser::excerpt(text, text.size()), QString());
        QVERIFY(parser::excerpt(QString("长").repeated(1000), 0).size() < 100);
    }

    void excerpt_keeps_characters_whole()
    {
        const QString text = "字" + QString("😀").repeated(100);
        QVERIFY(parser::excerpt(text, 0).isValidUtf16());
        QVERIFY(parser::excerpt(text, 21, 3).isValidUtf16());
    }

    void former_default_rules_are_recognized()
    {
        QVERIFY(parser::is_former_default_chapter_regex(parser::legacy_default_chapter_regex()));
        QVERIFY(parser::is_former_default_chapter_regex(
            "^(?:[^\\r\\n]{0,30}[ \\t　卷部集篇】》\\])）:：·.、])?第[0-9０-９零〇一二两三四五六七八九十百千万]+章[^\\r\\n]*"));
        QVERIFY(!parser::is_former_default_chapter_regex(parser::default_chapter_regex()));
        QVERIFY(!parser::is_former_default_chapter_regex("^Chapter"));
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
