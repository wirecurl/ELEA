#include "smartalbumform.h"

#include <QLocale>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;

namespace {

const QString album = u"0199c2a4-0000-7000-8000-000000000001"_s;
const QString mia = u"0199c2a4-0000-7000-8000-00000000000a"_s;
const QString gone = u"0199c2a4-0000-7000-8000-00000000000b"_s;

elea::bridge::CriteriaResult criteria()
{
    return {elea::bridge::ErrorKind::None, {}, elea::bridge::new_criteria()};
}

elea::bridge::RuleChoices choices()
{
    elea::bridge::RuleChoices choices{};
    const auto person = [](const QString &id, const char *name) {
        elea::bridge::PersonSummary person{};
        person.id = rust::String(id.toStdString());
        person.name = rust::String(name);
        person.count = 3;
        return person;
    };
    choices.people.push_back(person(u"0199c2a4-0000-7000-8000-00000000000c"_s, "Zoé"));
    choices.people.push_back(person(mia, "Mia"));
    elea::bridge::RulePlace place{};
    place.id = rust::String("2867714");
    place.city = rust::String("München");
    place.region = rust::String("Bayern");
    place.country_code = rust::String("DE");
    for (const char *name : {"Munich", "Bavaria", "München", "Bayern"})
        place.names.push_back(rust::String(name));
    choices.places.push_back(place);
    choices.cameras.push_back({rust::String("Canon\x1f"
                                            "Canon EOS R6"),
                               rust::String("Canon"), rust::String("Canon EOS R6")});
    return choices;
}

void start(SmartAlbumForm &form)
{
    form.setChoices(choices());
    form.setCriteria(criteria());
}

QStringList labels(const QVariantList &offered)
{
    QStringList labels;
    for (const QVariant &choice : offered)
        labels.append(choice.toMap()[u"label"_s].toString());
    return labels;
}

} // namespace

class TestSmartAlbumForm : public QObject
{
    Q_OBJECT

private slots:
    // How a list is joined depends on the locale, which is C on a machine without one.
    void initTestCase() { QLocale::setDefault(QLocale(QLocale::English, QLocale::UnitedStates)); }

    void beginsWithNothingChosen()
    {
        SmartAlbumForm form;
        QVERIFY(!form.complete());
        start(form);
        QCOMPARE(form.status(), SmartAlbumForm::Status::Ready);
        QVERIFY(!form.complete());
        QCOMPARE(form.preview(), SmartAlbumForm::Preview::Incomplete);
        QCOMPARE(form.year(), QDate::currentDate().year());
        QCOMPARE(form.count(), 12);
        QVERIFY(form.inMonths());

        form.setAnyPerson(true);
        QVERIFY(!form.complete());
        form.setFavourites(true);
        QVERIFY(form.complete());
        form.setFavourites(false);
        QVERIFY(!form.complete());
        form.setScope(SmartAlbumForm::Scope::Shared);
        QVERIFY(form.complete());
    }

    void aPeriodNeedsADayAndTheRightOrder()
    {
        SmartAlbumForm form;
        start(form);
        form.setTime(SmartAlbumForm::Time::Dates);
        QCOMPARE(form.timeProblem(), SmartAlbumForm::TimeProblem::NoDay);
        QVERIFY(!form.complete());
        form.setLastDay(u"2024-02-29"_s);
        QCOMPARE(form.timeProblem(), SmartAlbumForm::TimeProblem::None);
        QVERIFY(form.complete());
        form.setFirstDay(u"2024-03-01"_s);
        QCOMPARE(form.timeProblem(), SmartAlbumForm::TimeProblem::Order);
        QVERIFY(!form.complete());
        QCOMPARE(form.firstDay(), u"2024-03-01"_s);

        // What was entered waits while another time is chosen.
        form.setTime(SmartAlbumForm::Time::Year);
        QVERIFY(form.complete());
        form.setTime(SmartAlbumForm::Time::Dates);
        QCOMPARE(form.lastDay(), u"2024-02-29"_s);
        form.setFirstDay({});
        QCOMPARE(form.timeProblem(), SmartAlbumForm::TimeProblem::None);
    }

    void saysWhatIsChosenAndFindsWhatThereIs()
    {
        SmartAlbumForm form;
        start(form);
        QCOMPARE(labels(form.offered(u"people"_s, {})), (QStringList{u"Mia"_s, u"Zoé"_s}));
        QCOMPARE(labels(form.offered(u"people"_s, u"zoe"_s)), QStringList{u"Zoé"_s});
        QCOMPARE(labels(form.offered(u"cameras"_s, {})), QStringList{u"Canon EOS R6"_s});
        // In either language.
        QCOMPARE(form.offered(u"places"_s, u"munich"_s).size(), 1);
        QCOMPARE(form.offered(u"withoutPlaces"_s, u"bayern"_s).size(), 1);
        QCOMPARE(form.offered(u"places"_s, u"berlin"_s).size(), 0);

        form.choose(u"people"_s, {mia, gone});
        QCOMPARE(form.chosen()[u"people"_s].toStringList(), (QStringList{mia, gone}));
        QCOMPARE(form.summaries()[u"people"_s].toString(), u"Mia and Unknown"_s);
        form.setAnyPerson(true);
        QCOMPARE(form.summaries()[u"people"_s].toString(), u"Mia or Unknown"_s);
        QCOMPARE(form.chosen()[u"people"_s].toStringList(), (QStringList{mia, gone}));
        form.setAnyPerson(false);
        QCOMPARE(form.summaries()[u"withoutPeople"_s].toString(), QString());
        QCOMPARE(labels(form.offered(u"people"_s, {})), (QStringList{u"Mia"_s, u"Zoé"_s, u"Unknown"_s}));
        QVERIFY(form.complete());
    }

    void listsWithAnOrWhereOneIsEnough_data()
    {
        QTest::addColumn<QString>("list");
        QTest::addColumn<QString>("summary");
        for (const char *list : {"places", "cameras", "contributors", "albums"})
            QTest::newRow(list) << QString::fromLatin1(list) << u"Unknown or Unknown or Unknown"_s;
        // None of these may be on a photo.
        for (const char *list : {"withoutPeople", "withoutPlaces"})
            QTest::newRow(list) << QString::fromLatin1(list) << u"Unknown, Unknown, and Unknown"_s;
    }

    void listsWithAnOrWhereOneIsEnough()
    {
        QFETCH(const QString, list);
        QFETCH(const QString, summary);
        SmartAlbumForm form;
        start(form);
        form.choose(list, {u"1"_s, u"2"_s, u"3"_s});
        QCOMPARE(form.summaries()[list].toString(), summary);
    }

    void whatItCannotReadIsNoneOfItsOwn()
    {
        SmartAlbumForm form;
        form.setChoices(choices());
        auto told = criteria();
        told.criteria.json = rust::String(R"({"version":1,"scope":"all","time":{"type":"season"},"weather":["rain"]})");
        told.criteria.unreadable.push_back(elea::bridge::Criterion::Time);
        told.criteria.has_unknown = true;
        told.criteria.lacks_something = true;
        form.setCriteria(told);
        QCOMPARE(form.unreadable(), QStringList{u"time"_s});
        QVERIFY(form.hasUnknown());
        QVERIFY(form.lacksSomething());
        QVERIFY(form.complete());
    }

    void aCollectionIsACriterion()
    {
        SmartAlbumForm form;
        start(form);
        form.setCollection(u"selfies"_s);
        QVERIFY(form.complete());
        QCOMPARE(form.collection(), u"selfies"_s);
        form.setCollection({});
        QVERIFY(!form.complete());

        auto told = criteria();
        told.criteria.unreadable.push_back(elea::bridge::Criterion::Collection);
        form.setCriteria(told);
        QCOMPARE(form.unreadable(), QStringList{u"collection"_s});
    }

    void starsAndKeywordsAreCriteria()
    {
        SmartAlbumForm form;
        auto offered = choices();
        offered.keywords.push_back(rust::String("Strand"));
        offered.keywords.push_back(rust::String("Käse"));
        form.setChoices(offered);
        form.setCriteria(criteria());
        form.setStars(4);
        QVERIFY(form.complete());
        form.setStars(0);
        QVERIFY(!form.complete());
        form.setUnrated(true);
        QVERIFY(form.complete());
        form.setStars(3);
        QVERIFY2(!form.unrated(), "it is one or the other");
        form.setUnrated(true);
        QCOMPARE(form.stars(), 0);
        form.setUnrated(false);
        QVERIFY(!form.complete());

        QCOMPARE(labels(form.offered(u"keywords"_s, {})), (QStringList{u"Strand"_s, u"Käse"_s}));
        QCOMPARE(labels(form.offered(u"keywords"_s, u"kase"_s)), QStringList{u"Käse"_s});
        form.choose(u"keywords"_s, {u"Käse"_s, u"Strand"_s});
        QVERIFY(form.complete());
        QCOMPARE(form.summaries()[u"keywords"_s].toString(), u"Käse or Strand"_s);
        QVERIFY2(!form.allKeywords(), "an album gathers unless told otherwise");
        form.setAllKeywords(true);
        QCOMPARE(form.summaries()[u"keywords"_s].toString(), u"Käse and Strand"_s);
        QVERIFY(form.allKeywords() && form.preview() == SmartAlbumForm::Preview::Asking);

        auto told = criteria();
        told.criteria.unreadable.push_back(elea::bridge::Criterion::Rating);
        told.criteria.unreadable.push_back(elea::bridge::Criterion::Keywords);
        form.setCriteria(told);
        QCOMPARE(form.unreadable(), (QStringList{u"rating"_s, u"keywords"_s}));
    }

    void criteriaOfALaterFormAreLeftAlone()
    {
        SmartAlbumForm form;
        auto told = criteria();
        told.criteria.json = rust::String(R"({"version":2})");
        told.criteria.newer = true;
        form.setCriteria(told);
        QCOMPARE(form.status(), SmartAlbumForm::Status::Newer);
        QVERIFY(!form.complete());
    }

    void showsWhatMatches()
    {
        SmartAlbumForm form;
        start(form);
        form.setKind(SmartAlbumForm::Kind::Videos);
        QCOMPARE(form.preview(), SmartAlbumForm::Preview::Asking);
        QCOMPARE(form.matches(), -1);
        elea::bridge::CriteriaPreview preview{};
        preview.count = 7;
        preview.newest.push_back(3);
        preview.newest.push_back(1);
        form.setPreview(preview);
        QCOMPARE(form.preview(), SmartAlbumForm::Preview::Ready);
        QCOMPARE(form.matches(), 7);
        QCOMPARE(form.newest(), (QVariantList{qint64(3), qint64(1)}));

        // It stays until the next one is there, but not when nothing is looked for.
        form.setFavourites(true);
        QCOMPARE(form.preview(), SmartAlbumForm::Preview::Asking);
        QCOMPARE(form.matches(), 7);
        form.setFavourites(false);
        form.setKind(SmartAlbumForm::Kind::Any);
        QCOMPARE(form.preview(), SmartAlbumForm::Preview::Incomplete);
        QCOMPARE(form.matches(), -1);
        QCOMPARE(form.newest(), QVariantList{});
    }

    void withoutTheServerNothingBegins()
    {
        QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        SmartAlbumForm form;
        form.setProperty("library", QVariant::fromValue(&library));
        form.load({});
        QCOMPARE(form.status(), SmartAlbumForm::Status::Asking);
        QTRY_COMPARE(form.status(), SmartAlbumForm::Status::Failed);
        QVERIFY(form.problem() != PhotoLibrary::Problem::None);

        // An answer about the album before is not taken for one about the next.
        form.load(album);
        form.load({});
        QVERIFY(library.workers().waitForDone(10'000));
        QTRY_COMPARE(form.status(), SmartAlbumForm::Status::Failed);
        QCOMPARE(form.album(), QString());
    }

    void saysWhyItWasNotSavedAndKeepsWhatWasEntered()
    {
        QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        SmartAlbumForm form;
        form.setProperty("library", QVariant::fromValue(&library));
        start(form);
        QSignalSpy saved(&form, &SmartAlbumForm::saved);
        QSignalSpy failed(&form, &SmartAlbumForm::failed);

        form.save(u"Trip"_s, false);
        QVERIFY(!form.busy());
        form.setYear(2024);
        form.setTime(SmartAlbumForm::Time::Year);
        form.save(u"Trip"_s, false);
        QVERIFY(form.busy());
        form.save(u"Trip"_s, false);
        QVERIFY(failed.wait());
        QCOMPARE(failed.count(), 1);
        QCOMPARE(saved.count(), 0);
        QVERIFY(!form.busy());
        QCOMPARE(form.year(), 2024);
        QVERIFY(form.complete());

        // Nor does what matches come without the server.
        QTRY_COMPARE(form.preview(), SmartAlbumForm::Preview::Failed);
        QCOMPARE(form.matches(), -1);
    }
};

QTEST_MAIN(TestSmartAlbumForm)
#include "tst_smartalbumform.moc"
