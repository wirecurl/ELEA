#include "datetexts.h"

#include <QTest>

#include <algorithm>

using namespace Qt::StringLiterals;

namespace {

const QLocale german(QLocale::German, QLocale::Germany);
const QLocale english(QLocale::English, QLocale::UnitedStates);

elea::bridge::Moment moment(qint64 local, std::optional<int> offset = {})
{
    return {local, 0, offset.has_value(), offset.value_or(0)};
}

QString labelOf(const QVariantList &options, int offset)
{
    const auto found = std::ranges::find_if(options, [offset](const QVariant &option) {
        return option.toMap()[u"value"_s] == offset;
    });
    return found != options.end() ? found->toMap()[u"label"_s].toString() : QString();
}

} // namespace

class TestDateTexts : public QObject
{
    Q_OBJECT

private slots:
    void writesAMoment()
    {
        QCOMPARE(momentText(moment(1'714'572'300, 7200), german), u"1. Mai 2024, 14:05 · UTC+02:00"_s);
        QCOMPARE(momentText(moment(1'714'572'307), german), u"1. Mai 2024, 14:05:07"_s);
        QCOMPARE(momentText(moment(1'714'572'300, -12600), english).simplified(), u"May 1, 2024, 2:05 PM · UTC−03:30"_s);
        QCOMPARE(momentText(moment(-3'000'000'000), german), u"7. Dezember 1874, 18:40"_s);
    }

    void writesAPlaceInAVideo()
    {
        QCOMPARE(placeText(0, english), u"0:00.0"_s);
        QCOMPARE(placeText(2049, english), u"0:02.0"_s);
        QCOMPARE(placeText(2050, german), u"0:02,1"_s);
        QCOMPARE(placeText(59'960, english), u"1:00.0"_s);
        QCOMPARE(placeText(754'300, german), u"12:34,3"_s);
        QCOMPARE(placeText(3'605'000, english), u"1:00:05.0"_s);
    }

    void readsATimeOfDay_data()
    {
        QTest::addColumn<QString>("text");
        QTest::addColumn<QTime>("time");
        QTest::newRow("24 hours") << u"14:05"_s << QTime(14, 5);
        QTest::newRow("seconds") << u" 9:05:30 "_s << QTime(9, 5, 30);
        QTest::newRow("dots") << u"14.05"_s << QTime(14, 5);
        QTest::newRow("afternoon") << u"2:05 pm"_s << QTime(14, 5);
        QTest::newRow("narrow space") << u"2:05 PM"_s << QTime(14, 5);
        QTest::newRow("midnight") << u"12:00 a.m."_s << QTime(0, 0);
        QTest::newRow("noon") << u"12:00 PM"_s << QTime(12, 0);
        QTest::newRow("no such hour") << u"24:00"_s << QTime();
        QTest::newRow("no such afternoon") << u"14:05 pm"_s << QTime();
        QTest::newRow("no such minute") << u"14:60"_s << QTime();
        QTest::newRow("hour alone") << u"14"_s << QTime();
        QTest::newRow("empty") << QString() << QTime();
        QTest::newRow("other digits") << u"١٤:٠٥"_s << QTime();
    }

    void readsATimeOfDay()
    {
        QFETCH(const QString, text);
        QFETCH(const QTime, time);
        QCOMPARE(timeOfDay(text).value_or(QTime()), time);
    }

    void readsWhatItWrites()
    {
        for (const QTime time : {QTime(0, 0), QTime(12, 30), QTime(14, 5, 7), QTime(23, 59, 59)}) {
            for (const QLocale &locale : {german, english})
                QCOMPARE(timeOfDay(timeOfDayText(time, locale)), time);
        }
    }

    void namesAnOffsetAfterTheZonesThatHadItThatDay()
    {
        const QVariantList summer = offsetOptions(QDate(2024, 7, 1), {}, german);
        QVERIFY2(labelOf(summer, 7200).startsWith(u"UTC+02:00 · Mitteleuropäische Sommerzeit"_s), qPrintable(labelOf(summer, 7200)));
        const QVariantList winter = offsetOptions(QDate(2024, 1, 1), {}, german);
        QVERIFY2(labelOf(winter, 3600).startsWith(u"UTC+01:00 · Mitteleuropäische"_s), qPrintable(labelOf(winter, 3600)));
        QVERIFY(!labelOf(winter, 19800).isEmpty());
        QVERIFY(std::ranges::is_sorted(summer, {}, [](const QVariant &option) { return option.toMap()[u"value"_s].toInt(); }));
    }

    void offersAnOffsetNoZoneHas()
    {
        QCOMPARE(labelOf(offsetOptions(QDate(2024, 7, 1), 1234), 1234), u"UTC+00:21"_s);
        QCOMPARE(labelOf(offsetOptions(QDate(2024, 7, 1), {}), 1234), QString());
    }

    void knowsTheOffsetsOfAnyDay()
    {
        for (const QDate day : {QDate(1850, 2, 3), QDate(1976, 2, 29), QDate(2024, 2, 29)})
            QVERIFY(!labelOf(offsetOptions(day, {}), 3600).isEmpty());
    }
};

QTEST_GUILESS_MAIN(TestDateTexts)
#include "tst_datetexts.moc"
