#include "typeface.h"

#include <QFile>
#include <QFontInfo>
#include <QGuiApplication>
#include <QRegularExpression>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;

namespace {

const QString bundled = u":/qt/qml/Elea/fonts"_s;

// Qt adds the foundry when the system has another Fira Sans; CTDB is the bundled one's.
bool isBundledFamily(const QString &family)
{
    return family == u"Fira Sans"_s || family == u"Fira Sans [CTDB]"_s;
}

} // namespace

class TestTypeface : public QObject
{
    Q_OBJECT

private slots:
    // These two run first: once registered, the bundled faces stay.
    void keepsTheSystemFontWithoutTheFiles()
    {
        const QFont before = QGuiApplication::font();
        QTemporaryDir empty;
        QVERIFY(empty.isValid());
        QTest::ignoreMessage(QtWarningMsg, QRegularExpression(u"Could not load the font .*FiraSans-Regular\\.ttf"_s));
        QVERIFY(!useTypeface(empty.path()));
        QCOMPARE(QGuiApplication::font(), before);
    }

    void keepsTheSystemFontWhenAFaceIsMissing()
    {
        const QFont before = QGuiApplication::font();
        QTemporaryDir partial;
        QVERIFY(partial.isValid());
        QVERIFY(QFile::copy(bundled + u"/FiraSans-Regular.ttf"_s, partial.filePath(u"FiraSans-Regular.ttf"_s)));
        QTest::ignoreMessage(QtWarningMsg, QRegularExpression(u"Could not load the font .*FiraSans-Italic\\.ttf"_s));
        QVERIFY(!useTypeface(partial.path()));
        QCOMPARE(QGuiApplication::font(), before);
    }

    void makesFiraSansTheApplicationFont()
    {
        const qreal size = QGuiApplication::font().pointSizeF();
        QVERIFY(useTypeface(bundled));
        QCOMPARE(QGuiApplication::font().family(), u"Fira Sans"_s);
        QCOMPARE(QGuiApplication::font().pointSizeF(), size);
    }

    void resolvesEveryWeightTheViewsUse_data()
    {
        QTest::addColumn<QFont::Weight>("weight");
        QTest::addColumn<bool>("italic");
        QTest::addColumn<QString>("style");
        QTest::newRow("regular") << QFont::Normal << false << u"Regular"_s;
        QTest::newRow("italic") << QFont::Normal << true << u"Italic"_s;
        QTest::newRow("medium") << QFont::Medium << false << u"Medium"_s;
        QTest::newRow("semibold") << QFont::DemiBold << false << u"SemiBold"_s;
        QTest::newRow("bold") << QFont::Bold << false << u"Bold"_s;
        QTest::newRow("extrabold") << QFont::ExtraBold << false << u"ExtraBold"_s;
    }

    void resolvesEveryWeightTheViewsUse()
    {
        QFETCH(QFont::Weight, weight);
        QFETCH(bool, italic);
        QFETCH(QString, style);
        QFont font = QGuiApplication::font();
        font.setWeight(weight);
        font.setItalic(italic);
        const QFontInfo info(font);
        QVERIFY2(isBundledFamily(info.family()), qPrintable(info.family()));
        QCOMPARE(info.styleName(), style);
    }
};

QTEST_MAIN(TestTypeface)
#include "tst_typeface.moc"
