#include "memorydays.h"

#include <QTest>

using namespace Qt::StringLiterals;

namespace {

qint64 at(int year, int month, int day, int hour)
{
    return QDateTime(QDate(year, month, day), QTime(hour, 0), QTimeZone::UTC).toSecsSinceEpoch();
}

// Whether and which spaces surround the dash changes with the version of ICU.
QString withoutSpaces(QString text)
{
    text.removeIf([](QChar letter) { return letter.isSpace(); });
    return text;
}

} // namespace

class TestMemoryDays : public QObject
{
    Q_OBJECT

private slots:
    void namesTheDaysOfATripInShort_data()
    {
        QTest::addColumn<QLocale>("locale");
        QTest::addColumn<QDate>("last");
        QTest::addColumn<QString>("days");
        const QLocale german(QLocale::German, QLocale::Germany);
        const QLocale american(QLocale::English, QLocale::UnitedStates);
        QTest::newRow("German") << german << QDate(2024, 12, 31) << u"30.–31.Dez.2024"_s;
        QTest::newRow("American") << american << QDate(2024, 12, 31) << u"Dec30–31,2024"_s;
        QTest::newRow("across years") << american << QDate(2025, 1, 2) << u"Dec30,2024–Jan2,2025"_s;
        QTest::newRow("one day") << german << QDate(2024, 12, 30) << u"30.Dez.2024"_s;
    }

    void namesTheDaysOfATripInShort()
    {
        QFETCH(const QLocale, locale);
        QFETCH(const QDate, last);
        QTEST(withoutSpaces(daySpan(QDate(2024, 12, 30), last, locale)), "days");
    }

    void namesBothDaysOfFebruary_data()
    {
        QTest::addColumn<QLocale>("locale");
        QTest::addColumn<QString>("days");
        QTest::newRow("German") << QLocale(QLocale::German, QLocale::Germany) << u"28.–29.Februar2024"_s;
        QTest::newRow("British") << QLocale(QLocale::English, QLocale::UnitedKingdom) << u"28–29February2024"_s;
        QTest::newRow("American") << QLocale(QLocale::English, QLocale::UnitedStates) << u"February28–29,2024"_s;
        QTest::newRow("C") << QLocale::c() << u"February28–29,2024"_s;
    }

    void namesBothDaysOfFebruary()
    {
        QFETCH(const QLocale, locale);
        QFETCH(const QString, days);
        QCOMPARE(withoutSpaces(memoryDays(at(2024, 2, 28, 0), at(2024, 2, 29, 23), 2024, locale)), days);
    }

    void namesTheOneDayAllWereTaken()
    {
        const QLocale german(QLocale::German, QLocale::Germany);
        QCOMPARE(memoryDays(at(2024, 2, 29, 1), at(2024, 2, 29, 23), 2024, german), u"Donnerstag, 29. Februar 2024"_s);
        QCOMPARE(memoryDays(at(2023, 12, 23, 9), at(2023, 12, 23, 9), 2023, german), u"Samstag, 23. Dezember 2023"_s);
    }

    void putsTheDayImmichShowsAMemoryIntoItsYear()
    {
        const QLocale german(QLocale::German, QLocale::Germany);
        const qint64 leapDay = at(2024, 2, 29, 0);
        QCOMPARE(memoryDays(leapDay, leapDay, 2020, german), u"Samstag, 29. Februar 2020"_s);
        QCOMPARE(memoryDays(leapDay, leapDay, 2023, german), u"Dienstag, 28. Februar 2023"_s);
    }
};

QTEST_GUILESS_MAIN(TestMemoryDays)
#include "tst_memorydays.moc"
