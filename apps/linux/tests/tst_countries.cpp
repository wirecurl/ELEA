#include "countries.h"

#include <QTest>

using namespace Qt::StringLiterals;

class TestCountries : public QObject
{
    Q_OBJECT

private slots:
    void namesACountryInTheLanguageOfTheLocale()
    {
        const QLocale english(QLocale::English, QLocale::UnitedKingdom);
        const QLocale german(QLocale::German, QLocale::Germany);
        QCOMPARE(countryName(u"DE"_s, english), u"Germany"_s);
        QCOMPARE(countryName(u"DE"_s, german), u"Deutschland"_s);
        QCOMPARE(countryName(u"AT"_s, german), u"Österreich"_s);
        QCOMPARE(countryName(u"XK"_s, english), u"Kosovo"_s);
    }

    void namesPlacesInGermanWhereverGermanIsSpoken()
    {
        QVERIFY(namesInGerman(QLocale(QLocale::German, QLocale::Switzerland)));
        QVERIFY(!namesInGerman(QLocale(QLocale::English, QLocale::Germany)));
        QVERIFY(!namesInGerman(QLocale::c()));
    }

    void keepsWhatNamesNoCountry()
    {
        const QLocale english(QLocale::English, QLocale::UnitedKingdom);
        QCOMPARE(countryName(u"AA"_s, english), u"AA"_s);
        for (const QString &code : {u""_s, u"de"_s, u"DEU"_s, u"D"_s, u"DE@calendar=x"_s, u"ÄÖ"_s})
            QCOMPARE(countryName(code, english), code);
    }
};

QTEST_GUILESS_MAIN(TestCountries)
#include "tst_countries.moc"
