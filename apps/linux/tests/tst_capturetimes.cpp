#include "capturetimes.h"

#include <QDateTime>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;

namespace {

using elea::bridge::CorrectionKind;

// 1 May 2024, 14:05:07 on the clock there.
constexpr qint64 kAfternoon = 1'714'572'307;

elea::bridge::Moment moment(qint64 local, std::uint32_t nanos = 0, std::optional<int> offset = 7200)
{
    return {local, nanos, offset.has_value(), offset.value_or(0)};
}

elea::bridge::CaptureTimes answer(const QList<qint64> &dated, const elea::bridge::Moment &first,
                                  const elea::bridge::Moment &last)
{
    elea::bridge::CaptureTimes times{};
    times.error = elea::bridge::ErrorKind::None;
    for (const qint64 key : dated)
        times.dated.push_back(key);
    times.first = first;
    times.last = last;
    times.has_offset = first.has_offset && last.has_offset && first.offset == last.offset;
    times.offset = times.has_offset ? first.offset : 0;
    return times;
}

} // namespace

class TestCaptureTimes : public QObject
{
    Q_OBJECT

private slots:
    void initTestCase() { QLocale::setDefault(QLocale(QLocale::German, QLocale::Germany)); }

    void init()
    {
        QVERIFY(m_directory.isValid());
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        m_times = std::make_unique<CaptureTimes>();
        m_times->setProperty("library", QVariant::fromValue(m_library.get()));
    }

    void cleanup()
    {
        m_times.reset();
        m_library.reset();
    }

    void startsFromTheTimeOfOne()
    {
        ask({1}, answer({1}, moment(kAfternoon, 5), moment(kAfternoon, 5)));
        QCOMPARE(m_times->mode(), CaptureTimes::Mode::Set);
        QCOMPARE(m_times->day(), u"2024-05-01"_s);
        QCOMPARE(m_times->time(), u"14:05:07"_s);
        QCOMPARE(m_times->offset(), QVariant(7200));
        QVERIFY2(!m_times->ready(), "nothing changed yet");
        QVERIFY(m_times->outcomes().isEmpty());

        // The time stays, and with it what orders the photos of one second.
        m_times->setDay(u"2023-05-01"_s);
        QVERIFY(m_times->ready());
        QCOMPARE(m_times->correction()->moment.nanos, 5);
        const QVariantMap outcome = m_times->outcomes().value(0).toMap();
        QCOMPARE(outcome[u"before"_s], u"1. Mai 2024, 14:05:07 · UTC+02:00"_s);
        QCOMPARE(outcome[u"after"_s], u"1. Mai 2023, 14:05:07 · UTC+02:00"_s);

        m_times->setTime(u"9:30"_s);
        const auto correction = m_times->correction();
        QCOMPARE(correction->kind, CorrectionKind::Time);
        QCOMPARE(correction->moment.local, QDateTime(QDate(2023, 5, 1), QTime(9, 30), QTimeZone::UTC).toSecsSinceEpoch());
        QCOMPARE(correction->moment.nanos, 0);
        QCOMPARE(m_times->readable(), u"09:30"_s);

        m_times->setTime(u"half past"_s);
        QVERIFY(!m_times->timeValid() && !m_times->ready());
        QCOMPARE(m_times->readable(), u"half past"_s);
    }

    void aTimeZoneAloneIsAChange()
    {
        ask({1}, answer({1}, moment(kAfternoon), moment(kAfternoon)));
        m_times->setOffset({});
        QVERIFY(m_times->ready());
        QVERIFY(!m_times->correction()->moment.has_offset);
        m_times->setOffset(QVariant::fromValue(nullptr));
        QVERIFY(!m_times->offset().isValid());
        m_times->setOffset(7200);
        QVERIFY(!m_times->ready());
    }

    void setsATimeWhereThereIsNone()
    {
        ask({1}, answer({}, {}, {}));
        QCOMPARE(m_times->undated(), 1);
        QCOMPARE(m_times->day(), QString());
        QVERIFY(!m_times->ready());
        m_times->setDay(u"1999-12-31"_s);
        QVERIFY(m_times->ready());
        const QVariantMap outcome = m_times->outcomes().value(0).toMap();
        QCOMPARE(outcome[u"before"_s], u"No capture time"_s);
        QCOMPARE(outcome[u"after"_s], u"31. Dezember 1999, 12:00"_s);
    }

    void shiftsOnlyThoseWithATime()
    {
        ask({1, 2, 3}, answer({3, 1}, moment(kAfternoon), moment(kAfternoon + 60)));
        QCOMPARE(m_times->mode(), CaptureTimes::Mode::Shift);
        QCOMPARE(m_times->undated(), 1);
        QVERIFY(!m_times->ready());
        m_times->setShift(-3600);
        QVERIFY(m_times->ready());
        QCOMPARE(m_times->affected(), QList<qint64>({3, 1}));
        QCOMPARE(m_times->correction()->kind, CorrectionKind::Shift);
        QCOMPARE(m_times->correction()->seconds, -3600);
        QCOMPARE(m_times->outcomes().size(), 2);
        QCOMPARE(m_times->outcomes()[1].toMap()[u"after"_s], u"1. Mai 2024, 13:06:07 · UTC+02:00"_s);

        m_times->setMode(CaptureTimes::Mode::Set);
        QCOMPARE(m_times->affected(), QList<qint64>({1, 2, 3}));
        QVERIFY2(m_times->ready(), "the three get one time");
    }

    void setsTheTimeZoneOfSeveral()
    {
        ask({1, 2}, answer({1, 2}, moment(kAfternoon, 0, 7200), moment(kAfternoon, 0, 3600)));
        m_times->setMode(CaptureTimes::Mode::Offset);
        QVERIFY2(!m_times->offset().isValid(), "they differ");
        QVERIFY(!m_times->ready());
        m_times->setOffset(7200);
        QVERIFY2(m_times->ready(), "one of them changes");
        QCOMPARE(m_times->correction()->kind, CorrectionKind::Offset);
        QCOMPARE(m_times->correction()->seconds, 7200);

        ask({1, 2}, answer({1, 2}, moment(kAfternoon), moment(kAfternoon)));
        m_times->setMode(CaptureTimes::Mode::Offset);
        QVERIFY2(!m_times->ready(), "both have it");
    }

    void refusesATimeTheServerWould()
    {
        ask({1, 2}, answer({1, 2}, moment(QDateTime(QDate(1800, 1, 2), QTime(0, 0), QTimeZone::UTC).toSecsSinceEpoch()), moment(kAfternoon)));
        m_times->setShift(-24 * 60 * 60);
        QVERIFY(!m_times->implausible() && m_times->ready());
        m_times->setShift(-24 * 60 * 60 - 60);
        QVERIFY(m_times->implausible() && !m_times->ready());
        QVERIFY(m_times->outcomes().isEmpty());
        m_times->setShift(99'999LL * 24 * 60 * 60);
        QVERIFY2(m_times->implausible(), "the last would be in the future");
        m_times->setMode(CaptureTimes::Mode::Set);
        m_times->setDay(QDate::currentDate().addDays(3).toString(Qt::ISODate));
        QVERIFY(m_times->implausible());
    }

    void saysWhatTheFileSays()
    {
        auto times = answer({1}, moment(kAfternoon), moment(kAfternoon));
        ask({1}, times);
        QCOMPARE(m_times->corrected(), QString());
        times.corrected = true;
        ask({1}, times);
        QCOMPARE(m_times->corrected(), u"Corrected. The file has no capture time."_s);
        times.has_original = true;
        times.original = moment(kAfternoon - 7, 0, {});
        ask({1}, times);
        QCOMPARE(m_times->corrected(), u"Corrected. In the file: 1. Mai 2024, 14:05"_s);
    }

    void saysWhyItCannotAsk()
    {
        QSignalSpy changed(m_times.get(), &CaptureTimes::changed);
        m_times->ask({1});
        QCOMPARE(m_times->status(), CaptureTimes::Status::Asking);
        QTRY_COMPARE(m_times->status(), CaptureTimes::Status::Failed);
        QVERIFY(m_times->problem() != PhotoLibrary::Problem::None);
        QVERIFY(!m_times->ready());
        QCOMPARE(m_times->undated(), 0);
    }

    void skipsAnAnswerThatWasOvertaken()
    {
        m_times->ask({1});
        m_times->ask({});
        QTest::qWait(100);
        QCOMPARE(m_times->status(), CaptureTimes::Status::None);
    }

private:
    // As the server would answer; nobody is signed in to the library.
    void ask(const QList<qint64> &keys, const elea::bridge::CaptureTimes &times)
    {
        m_times->ask(keys);
        QTRY_COMPARE(m_times->status(), CaptureTimes::Status::Failed);
        m_times->setResult(times);
        QCOMPARE(m_times->status(), CaptureTimes::Status::Ready);
    }

    QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<CaptureTimes> m_times;
};

QTEST_GUILESS_MAIN(TestCaptureTimes)
#include "tst_capturetimes.moc"
