#include "trimdraft.h"
#include "trimhistory.h"

#include <QAbstractItemModelTester>
#include <QLocale>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

#include <utility>

using namespace Qt::StringLiterals;
using elea::bridge::TrimState;
using elea::bridge::TrimStep;

namespace {

using Range = std::pair<qint64, qint64>;

Range range(const TrimDraft &draft)
{
    return {draft.start(), draft.end()};
}

// Three seconds of a video of ten.
elea::bridge::Trimming trimmed(TrimState state = TrimState::Ready, quint64 delay = 0)
{
    return {10'000, state, 2000, 5000, delay};
}

elea::bridge::TrimHistory history()
{
    elea::bridge::TrimHistory history{};
    history.versions.push_back({1, TrimStep::Trimmed, "Anna", 1'796'119'200, 2000, 5000, true});
    history.versions.push_back({2, TrimStep::Undone, "Ben", 1'796'119'300, 0, 0, false});
    history.versions.push_back({3, TrimStep::Trimmed, "Ben", 1'796'119'400, 0, 61'250, false});
    history.versions.push_back({4, TrimStep::Reset, "", 1'796'119'500, 0, 0, false});
    history.versions.push_back({5, TrimStep::TakenOver, "Ben", 1'796'119'600, 2000, 5000, false});
    return history;
}

QStringList column(const QAbstractItemModel &model, int role)
{
    QStringList texts;
    for (int row = 0; row < model.rowCount(); ++row)
        texts.append(model.index(row, 0).data(role).toString());
    return texts;
}

} // namespace

class TestTrimDraft : public QObject
{
    Q_OBJECT

private slots:
    void initTestCase() { QLocale::setDefault(QLocale::c()); }

    void beginsWithWhatTheVideoShows()
    {
        TrimDraft draft;
        draft.setTrimming(7, {10'000, TrimState::None, 0, 0, 0});
        QCOMPARE(range(draft), Range(0, 10'000));
        QVERIFY(draft.showsWhole() && !draft.isUnsaved());
        draft.setTrimming(7, trimmed());
        QCOMPARE(range(draft), Range(2000, 5000));
        QVERIFY(!draft.showsWhole() && !draft.isUnsaved() && !draft.canUndo() && !draft.canRedo());
        QCOMPARE(draft.extent().begins(), 2000);
        QCOMPARE(draft.extent().ends(), 5000);
    }

    void leavesASecondOrAllOfAShorterVideo_data()
    {
        QTest::addColumn<quint64>("whole");
        QTest::addColumn<bool>("isStart");
        QTest::addColumn<qint64>("at");
        QTest::addColumn<Range>("left");
        QTest::newRow("start") << quint64(10'000) << true << qint64(3210) << Range(3210, 10'000);
        QTest::newRow("start before the video") << quint64(10'000) << true << qint64(-5) << Range(0, 10'000);
        QTest::newRow("start too late") << quint64(10'000) << true << qint64(9900) << Range(9000, 10'000);
        QTest::newRow("end") << quint64(10'000) << false << qint64(3210) << Range(0, 3210);
        QTest::newRow("end too early") << quint64(10'000) << false << qint64(10) << Range(0, 1000);
        QTest::newRow("end after the video") << quint64(10'000) << false << qint64(12'000) << Range(0, 10'000);
        QTest::newRow("short start") << quint64(800) << true << qint64(300) << Range(0, 800);
        QTest::newRow("short end") << quint64(800) << false << qint64(300) << Range(0, 800);
        QTest::newRow("unknown length") << quint64(0) << true << qint64(300) << Range(0, 0);
    }

    void leavesASecondOrAllOfAShorterVideo()
    {
        QFETCH(const quint64, whole);
        QFETCH(const bool, isStart);
        QFETCH(const qint64, at);
        QFETCH(const Range, left);
        TrimDraft draft;
        draft.setTrimming(7, {whole, TrimState::None, 0, 0, 0});
        if (isStart)
            draft.setStart(at);
        else
            draft.setEnd(at);
        QCOMPARE(range(draft), left);
        QCOMPARE(draft.isUnsaved(), left != Range(0, qint64(whole)));
    }

    void aMoveOfAnEndIsOneStep()
    {
        TrimDraft draft;
        draft.setTrimming(7, trimmed());
        for (const qint64 at : {2100, 2200, 2300})
            draft.setStart(at);
        draft.setEnd(4500);
        QTest::qWait(1050);
        draft.setEnd(4400);
        QList<Range> before;
        while (draft.canUndo()) {
            draft.undo();
            before.append(range(draft));
        }
        QCOMPARE(before, (QList<Range>{{2300, 4500}, {2300, 5000}, {2000, 5000}}));
        QVERIFY(!draft.isUnsaved());
        draft.redo();
        QCOMPARE(range(draft), Range(2300, 5000));
        // Something new leaves nothing to redo, and is no part of the step before.
        draft.setStart(2400);
        QVERIFY(!draft.canRedo());
        draft.undo();
        QCOMPARE(range(draft), Range(2300, 5000));
    }

    void staysAsItIsWhereNothingChanges()
    {
        TrimDraft draft;
        draft.setTrimming(7, trimmed());
        const QSignalSpy changed(&draft, &TrimDraft::changed);
        draft.setStart(2000);
        draft.choose(2000, 5000);
        draft.undo();
        draft.redo();
        QCOMPARE(changed.count(), 0);
        draft.showWhole();
        QCOMPARE(changed.count(), 1);
        QVERIFY(draft.showsWhole() && draft.isUnsaved());
    }

    void tellsOfADelayThatShowsAsLongAsThePartIsTheSame()
    {
        TrimDraft draft;
        draft.setTrimming(7, trimmed(TrimState::Ready, 99));
        QCOMPARE(draft.delay(), 0);
        draft.setTrimming(7, trimmed(TrimState::Ready, 420));
        QCOMPARE(draft.delay(), 420);
        QVERIFY(TrimDraft::delayText(420).contains(u"0.4 s"_s));
        draft.setEnd(4000);
        QCOMPARE(draft.delay(), 0);
    }

    void aVideoThatIsGoneCannotBeTrimmed()
    {
        const QTemporaryDir directory;
        QVERIFY(directory.isValid());
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        TrimDraft draft;
        draft.setProperty("library", QVariant::fromValue(&library));
        draft.open(7);
        QCOMPARE(draft.key(), 7);
        QCOMPARE(draft.whole(), 0);
        const QSignalSpy failed(&library, &PhotoLibrary::changeFailed);
        QVERIFY(!draft.save().isValid());
        QCOMPARE(failed.count(), 1);
        QVERIFY(!library.isTrimmed(7));
        QVERIFY(!library.trimsVideos());
        QCOMPARE(library.videoExtent(7), VideoExtent());
    }

    void theHistoryGoesBackToEveryPart()
    {
        TrimDraft draft;
        draft.setTrimming(7, {90'000, TrimState::Ready, 2000, 5000, 0});
        TrimHistory model;
        const QAbstractItemModelTester tester(&model, QAbstractItemModelTester::FailureReportingMode::QtTest);
        model.setDraft(&draft);
        model.setResult(history());
        QCOMPARE(column(model, HistoryModel::TitleRole),
                 (QStringList{u"Taken over from a merged duplicate: Trimmed to 0:02.0 – 0:05.0"_s, u"Reset"_s,
                              u"Trimmed to 0:00.0 – 1:01.3"_s, u"Undone"_s, u"Trimmed to 0:02.0 – 0:05.0"_s, u"Original"_s}));
        const QStringList details = column(model, HistoryModel::DetailRole);
        QVERIFY(details[1].startsWith(u"Somebody who has left · "_s));
        QVERIFY(details[4].startsWith(u"Anna · "_s) && details[4].endsWith(u" · undone since"_s));
        QCOMPARE(details[5], QString());

        // Of those that are the same, it is the latest.
        const auto current = [&model] { return column(model, HistoryModel::CurrentRole).indexOf(u"true"_s); };
        QCOMPARE(current(), 0);
        model.choose(2);
        QCOMPARE(range(draft), Range(0, 61'250));
        QCOMPARE(current(), 2);
        model.choose(5);
        QVERIFY(draft.showsWhole());
        QCOMPARE(current(), 1);
        draft.setEnd(1500);
        QCOMPARE(current(), -1);
        model.choose(6);
        model.choose(-1);
        QCOMPARE(range(draft), Range(0, 1500));
    }

    void saysWhyThereIsNoHistoryAndAsksAgain()
    {
        const QTemporaryDir directory;
        QVERIFY(directory.isValid());
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        TrimDraft draft;
        TrimHistory model;
        model.setLibrary(&library);
        model.setDraft(&draft);
        draft.setTrimming(7, trimmed());
        QVERIFY(!model.isLoading());
        model.setActive(true);
        QVERIFY(model.isLoading());
        // Here the video is known to no server.
        QTRY_VERIFY(!model.isLoading());
        QVERIFY(model.problem() != PhotoLibrary::Problem::None);
        QCOMPARE(model.rowCount(), 0);
        model.load();
        QVERIFY(model.isLoading());
        QCOMPARE(model.problem(), PhotoLibrary::Problem::None);
        // What was asked for the video before is not listed.
        draft.setTrimming(8, {});
        QVERIFY(!model.isLoading());
        QTest::qWait(50);
        QCOMPARE(model.problem(), PhotoLibrary::Problem::None);
    }
};

QTEST_GUILESS_MAIN(TestTrimDraft)
#include "tst_trimdraft.moc"
