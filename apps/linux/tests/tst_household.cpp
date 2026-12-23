#include "household.h"

#include <QDateTime>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;

namespace {

elea::bridge::Household family()
{
    elea::bridge::Household household{};
    household.member = true;
    household.name = "Family";
    household.members.push_back({rust::String("Anna"), true});
    household.members.push_back({rust::String("Ben"), false});
    household.sent.push_back({rust::String("i1"), rust::String("Cleo"), rust::String("Anna"), 1'766'000'000});
    household.rules_known = true;
    household.rules.push_back({true, 2'461'000, true});
    household.rules.push_back({false, 0, false});
    return household;
}

} // namespace

class TestHousehold : public QObject
{
    Q_OBJECT

private slots:
    void showsWhoIsInTheSharedLibrary()
    {
        Household household;
        QSignalSpy changed(&household, &Household::changed);
        household.setHousehold(family());
        QCOMPARE(changed.count(), 1);
        QVERIFY(household.member());
        QCOMPARE(household.name(), u"Family"_s);
        QCOMPARE(household.members(),
                 (QVariantList{QVariantMap{{u"name"_s, u"Anna"_s}, {u"isUser"_s, true}},
                               QVariantMap{{u"name"_s, u"Ben"_s}, {u"isUser"_s, false}}}));
        QCOMPARE(household.received(), QVariantList{});
        const QVariantMap sent = household.sent().value(0).toMap();
        QCOMPARE(sent[u"id"_s], u"i1"_s);
        QCOMPARE(sent[u"user"_s], u"Cleo"_s);
        QCOMPARE(sent[u"invitedBy"_s], u"Anna"_s);
        QCOMPARE(sent[u"createdAt"_s].toDateTime(), QDateTime::fromSecsSinceEpoch(1'766'000'000));

        // Every refresh reads it again; what is the same must not rebuild the page.
        household.setHousehold(family());
        QCOMPARE(changed.count(), 1);

        household.setHousehold({});
        QCOMPARE(changed.count(), 2);
        QVERIFY(!household.member());
        QCOMPARE(household.members(), QVariantList{});
    }

    void showsTheRulesOnceTheServerSaidThem()
    {
        Household household;
        QSignalSpy changed(&household, &Household::rulesChanged);
        QVERIFY(!household.rulesKnown());
        QVERIFY(!household.canAddRule());

        household.setHousehold(family());
        QCOMPARE(changed.count(), 1);
        QVERIFY(household.rulesKnown());
        const QString day = QDate::fromJulianDay(2'461'000).toString(Qt::ISODate);
        QCOMPARE(household.rules(),
                 (QVariantList{QVariantMap{{u"start"_s, day}, {u"cameraOnly"_s, true}},
                               QVariantMap{{u"start"_s, QString()}, {u"cameraOnly"_s, false}}}));

        household.setHousehold(family());
        QCOMPARE(changed.count(), 1);

        auto none = family();
        none.rules.clear();
        household.setHousehold(none);
        QCOMPARE(changed.count(), 2);
        QCOMPARE(household.rules(), QVariantList{});
    }

    void takesNoMoreRulesThanTheServerKeeps()
    {
        Household household;
        auto full = family();
        while (full.rules.size() < size_t(Household::maxRules) - 1)
            full.rules.push_back({false, 0, true});
        household.setHousehold(full);
        QVERIFY(household.canAddRule());
        full.rules.push_back({false, 0, true});
        household.setHousehold(full);
        QVERIFY(!household.canAddRule());
    }

    void sortsThePeopleToInvite()
    {
        Household household;
        elea::bridge::PeopleResult result{};
        result.people.push_back({rust::String("1"), rust::String("Zoe")});
        result.people.push_back({rust::String("2"), rust::String("anna")});
        household.setPeople(result);
        QCOMPARE(household.peopleLoading(), Household::Loading::Done);
        QCOMPARE(household.people(),
                 (QVariantList{QVariantMap{{u"value"_s, u"2"_s}, {u"label"_s, u"anna"_s}},
                               QVariantMap{{u"value"_s, u"1"_s}, {u"label"_s, u"Zoe"_s}}}));

        household.setPeople({elea::bridge::ErrorKind::Offline, rust::String("connection refused"), {}});
        QCOMPARE(household.peopleLoading(), Household::Loading::Failed);
        QCOMPARE(household.peopleProblem(), PhotoLibrary::Problem::Offline);
        QCOMPARE(household.people(), QVariantList{});
    }

    void makesOneChangeAtATimeAndSaysWhyItFailed()
    {
        QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        Household household;
        household.setLibrary(&library);
        QSignalSpy busy(&household, &Household::busyChanged);
        QSignalSpy done(&household, &Household::done);
        QSignalSpy failed(&household, &Household::failed);

        household.create(u"Family"_s);
        QVERIFY(household.busy());
        household.join(u"i1"_s);
        QVERIFY(failed.wait());
        QCOMPARE(failed.count(), 1);
        QVERIFY(failed.first().last().toString().contains(u"signed in"_s));
        QCOMPARE(done.count(), 0);
        QVERIFY(!household.busy());
        QCOMPARE(busy.count(), 2);

        household.loadPeople();
        QCOMPARE(household.peopleLoading(), Household::Loading::Running);
        QTRY_COMPARE(household.peopleLoading(), Household::Loading::Failed);
    }

    void outlivesNoAnswerThatComesTooLate()
    {
        QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        {
            Household household;
            household.setLibrary(&library);
            household.create(u"Family"_s);
            household.loadPeople();
        }
        library.workers().waitForDone();
        QCoreApplication::processEvents();
    }

    void doesNothingWithoutALibrary()
    {
        Household household;
        household.create(u"Family"_s);
        household.loadPeople();
        household.removeRule(3);
        QVERIFY(!household.busy());
        QCOMPARE(household.peopleLoading(), Household::Loading::No);
    }
};

QTEST_GUILESS_MAIN(TestHousehold)
#include "tst_household.moc"
