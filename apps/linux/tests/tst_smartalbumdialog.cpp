#include "heldworkers.h"
#include "smartalbumform.h"

#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <algorithm>
#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

namespace {

QString personId(int number)
{
    return u"0199c2a4-0000-7000-8000-%1"_s.arg(number, 12, 10, QChar(u'0'));
}

elea::bridge::CriteriaResult criteria()
{
    return {elea::bridge::ErrorKind::None, {}, elea::bridge::new_criteria()};
}

elea::bridge::RuleChoices choices(int people)
{
    elea::bridge::RuleChoices choices{};
    for (int number = 1; number <= people; ++number) {
        elea::bridge::PersonSummary person{};
        person.id = rust::String(personId(number).toStdString());
        person.name = rust::String(u"Person %1"_s.arg(number, 2, 10, QChar(u'0')).toStdString());
        person.count = 1;
        choices.people.push_back(person);
    }
    choices.keywords.push_back(rust::String("Strand"));
    return choices;
}

} // namespace

// The dialog on criteria the test sets, as nobody is signed in.
class TestSmartAlbumDialog : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        QVERIFY(m_directory.isValid());
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
        m_engine = std::make_unique<QQmlEngine>();
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(1000, 700);
        QQmlComponent component(m_engine.get());
        component.setData("import QtQuick\nimport Elea\nItem {\n width: 1000; height: 700\n"
                          " property alias dialog: dialog\n SmartAlbumDialog { id: dialog }\n}",
                          {});
        m_root.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_dialog = m_root->property("dialog").value<QObject *>();
        m_form = m_root->findChild<SmartAlbumForm *>();
        if (m_form == nullptr)
            m_form = m_dialog->findChild<SmartAlbumForm *>();
        QVERIFY(m_form);
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
    }

    void cleanup()
    {
        m_root.reset();
        m_window.reset();
        m_engine.reset();
        m_library.reset();
    }

    void aNewAlbumNeedsANameAndACriterion()
    {
        askNew(1);
        QVERIFY(shows(u"Choose at least one criterion."_s));
        QTRY_VERIFY(named(u"smartName"_s)->hasActiveFocus());
        QVERIFY(!button(u"Create"_s)->isEnabled());
        QTest::keyClick(m_window.get(), Qt::Key_M);
        QVERIFY(!button(u"Create"_s)->isEnabled());

        click(named(u"favourites"_s));
        QVERIFY(m_form->favourites());
        QTRY_VERIFY(button(u"Create"_s)->isEnabled());
        QTest::keyClick(m_window.get(), Qt::Key_Backspace);
        named(u"smartName"_s)->setProperty("text", u"  "_s);
        QVERIFY(!button(u"Create"_s)->isEnabled());
    }

    void theFrameOfASwitchWithTheFocusIsWhole()
    {
        askNew(1);
        QQuickItem *favourites = named(u"favourites"_s);
        favourites->forceActiveFocus(Qt::TabFocusReason);
        const auto *indicator = favourites->property("indicator").value<QQuickItem *>();
        const QList<QQuickItem *> parts = indicator->childItems();
        const auto frame = std::ranges::find_if(parts, [](const QQuickItem *part) { return part->width() > 40; });
        QVERIFY(frame != parts.end());
        QTRY_VERIFY((*frame)->isVisible());
        const QQuickItem *view = favourites;
        while (view != nullptr && !view->clip())
            view = view->parentItem();
        QVERIFY(view);
        QTRY_VERIFY(view->boundingRect().contains((*frame)->mapRectToItem(view, (*frame)->boundingRect())));
    }

    void noMoreAreChosenThanTheServerTakes()
    {
        askNew(12);
        QStringList ten;
        for (int number = 1; number <= 10; ++number)
            ten.append(personId(number));
        m_form->choose(u"people"_s, ten);
        click(named(u"people"_s));
        QTRY_VERIFY(shows(u"No more than 10 can be chosen."_s));
        named(u"criteriaSearch"_s)->setProperty("text", u"11"_s);
        QTRY_VERIFY(!shows(u"Person 10"_s));
        QVERIFY(!button(u"Person 11"_s)->isEnabled());

        named(u"criteriaSearch"_s)->setProperty("text", u"person 1"_s);
        QTRY_VERIFY(shows(u"Person 10"_s));
        click(button(u"Person 10"_s));
        QTRY_VERIFY(button(u"Person 11"_s)->isEnabled());
        // Nothing holds before it is confirmed.
        QCOMPARE(m_form->chosen()[u"people"_s].toStringList(), ten);
        click(button(u"Person 11"_s));
        click(button(u"Choose"_s));
        ten.last() = personId(11);
        QTRY_COMPARE(m_form->chosen()[u"people"_s].toStringList(), ten);
        QTRY_VERIFY(shows(u"How many of these people a photo shows"_s));
    }

    void whatIsNotFoundOrNotThereIsSaid()
    {
        askNew(0);
        click(named(u"people"_s));
        QTRY_VERIFY(shows(u"Nobody has a name yet. Name people in the library to choose them here."_s));
        QTest::keyClick(m_window.get(), Qt::Key_Escape);

        m_form->setChoices(choices(1));
        QTRY_VERIFY(!shows(u"People with a name."_s));
        click(named(u"people"_s));
        QTRY_VERIFY(shows(u"Person 01"_s));
        named(u"criteriaSearch"_s)->setProperty("text", u"nobody"_s);
        QTRY_VERIFY(shows(u"Nobody with this name"_s));
        // What was looked for can be taken back.
        QVERIFY(named(u"criteriaSearch"_s)->isVisible());
    }

    void aYearIsTakenWhileItIsTyped()
    {
        askNew(1);
        m_form->setTime(SmartAlbumForm::Time::Year);
        QQuickItem *year = named(u"year"_s);
        QTRY_VERIFY(year->isVisible());
        year->forceActiveFocus();
        auto *input = year->property("contentItem").value<QQuickItem *>();
        QVERIFY(input);
        input->forceActiveFocus();
        QMetaObject::invokeMethod(input, "selectAll");
        const int before = m_form->year();
        for (const auto key : {Qt::Key_1, Qt::Key_9, Qt::Key_9})
            QTest::keyClick(m_window.get(), key);
        QCOMPARE(m_form->year(), before);
        QTest::keyClick(m_window.get(), Qt::Key_8);
        QCOMPARE(m_form->year(), 1998);
        QCOMPARE(input->property("text").toString(), u"1998"_s);
    }

    void theRestShowsOnDemandAndWhereItIsSet()
    {
        askNew(1);
        QVERIFY(!named(u"withoutPlaces"_s)->isVisible());
        named(u"moreCriteria"_s)->forceActiveFocus(Qt::TabFocusReason);
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QTRY_VERIFY(named(u"withoutPlaces"_s)->isVisible());
        // What the keys reach comes into sight.
        named(u"withoutPlaces"_s)->forceActiveFocus(Qt::TabFocusReason);
        const auto bottom = [this] {
            QQuickItem *row = named(u"withoutPlaces"_s);
            return row->mapToScene(QPointF(0, row->height())).y();
        };
        QTRY_VERIFY(bottom() < button(u"Create"_s)->mapToScene({}).y());

        askNew(1);
        QVERIFY(!named(u"withoutPlaces"_s)->isVisible());
        auto left = criteria();
        left.criteria.without_people.push_back(rust::String(personId(1).toStdString()));
        askCriteria(left);
        QTRY_VERIFY(named(u"withoutPeople"_s)->isVisible());
        QVERIFY(shows(u"Person 01"_s));
        QVERIFY(!named(u"smartName"_s)->isVisible());
    }

    void starsAndKeywordsAreOfferedWhereTheServerHasThemOrTheyAreSet()
    {
        askNew(1);
        named(u"moreCriteria"_s)->forceActiveFocus(Qt::TabFocusReason);
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QTRY_VERIFY(named(u"withoutPlaces"_s)->isVisible());
        QVERIFY2(!named(u"star1"_s)->isVisible() && !named(u"keywords"_s)->isVisible(), "no server told of any");

        auto set = criteria();
        set.criteria.stars = 3;
        set.criteria.keywords.push_back(rust::String("Strand"));
        askCriteria(set);
        QTRY_VERIFY(named(u"star1"_s)->isVisible());
        QVERIFY(shows(u"Strand"_s));
        const auto star = [this](int number) { return named(u"star%1"_s.arg(number)); };
        const auto lit = [&](int number) { return star(number)->property("lit").toBool(); };
        QVERIFY(lit(3) && !lit(4));
        star(5)->forceActiveFocus(Qt::TabFocusReason);
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QCOMPARE(m_form->stars(), 5);
        QTRY_VERIFY(lit(5));
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QCOMPARE(m_form->stars(), 0);
        QTRY_VERIFY(!named(u"star1"_s)->isVisible());
    }

    void noStarsAndAllKeywordsAreOfferedWhereTheyAreSet()
    {
        auto set = criteria();
        set.criteria.stars = 3;
        for (const char *keyword : {"Strand", "Zoo"})
            set.criteria.keywords.push_back(rust::String(keyword));
        askCriteria(set);
        QTRY_VERIFY(named(u"star1"_s)->isVisible());
        QVERIFY2(!named(u"unrated"_s)->isVisible() && !shows(u"All of them"_s), "the server does not take them");

        set.criteria.stars = 0;
        set.criteria.unrated = true;
        set.criteria.all_keywords = true;
        askCriteria(set);
        QTRY_VERIFY(named(u"unrated"_s)->isVisible());
        QVERIFY(named(u"unrated"_s)->property("chosen").toBool());
        QVERIFY(shows(u"How many of these keywords a photo has"_s));
        named(u"star2"_s)->forceActiveFocus(Qt::TabFocusReason);
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QCOMPARE(m_form->stars(), 2);
        QVERIFY(!m_form->unrated());
        const auto all = below(m_window->contentItem());
        const auto any = std::ranges::find_if(all, [](const QQuickItem *item) {
            return item->isVisible() && item->inherits("QQuickControl") && item->property("text") == u"Any of them"_s;
        });
        QVERIFY(any != all.end());
        (*any)->forceActiveFocus(Qt::TabFocusReason);
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QVERIFY(!m_form->allKeywords());
        QTRY_VERIFY(!shows(u"All of them"_s));
    }

    void collectionsAreOfferedWhereTheServerKnowsThem()
    {
        using elea::bridge::CollectionsState;
        // What it reads itself comes before what is said here.
        QTRY_COMPARE(m_library->collectionsState(), PhotoLibrary::Collections::Known);
        m_library->setCollections({CollectionsState::Untold, false, true, {}});
        askNew(1);
        QVERIFY(!named(u"collection"_s)->isVisible());
        m_library->setCollections({CollectionsState::Known, false, true, {}});
        QTRY_VERIFY(named(u"collection"_s)->isVisible());
        QCOMPARE(named(u"collection"_s)->property("displayText").toString(), u"Any collection"_s);
        named(u"collection"_s)->forceActiveFocus(Qt::TabFocusReason);
        QTest::keyClick(m_window.get(), Qt::Key_Down);
        QTRY_COMPARE(m_form->collection(), u"recentlyAdded"_s);
        QCOMPARE(named(u"collection"_s)->property("displayText").toString(), u"Recently added"_s);

        // Those a server has to recognise are there if it does, or if one is set.
        const auto choices = [&] { return named(u"collection"_s)->property("count").toInt(); };
        QCOMPARE(choices(), 11);
        m_library->setCollections({CollectionsState::Known, true, true, {}});
        QTRY_COMPARE(choices(), 16);
        m_form->setCollection(u"receipts"_s);
        m_library->setCollections({CollectionsState::Known, false, true, {}});
        QCOMPARE(choices(), 16);
        QCOMPARE(named(u"collection"_s)->property("displayText").toString(), u"Receipts"_s);
        m_form->setCollection(u"selfies"_s);
        QTRY_COMPARE(choices(), 11);
        QTRY_COMPARE(named(u"collection"_s)->property("displayText").toString(), u"Selfies"_s);

        // One that is set can be taken out in any case.
        m_library->setCollections({CollectionsState::Untold, false, true, {}});
        QVERIFY(named(u"collection"_s)->isVisible());
        m_form->setCollection({});
        QTRY_VERIFY(!named(u"collection"_s)->isVisible());
    }

    void whatThisVersionDoesNotKnowIsSaidAndLeftAlone()
    {
        auto later = criteria();
        later.criteria.unreadable.push_back(elea::bridge::Criterion::People);
        later.criteria.has_unknown = true;
        later.criteria.lacks_something = true;
        askCriteria(later);
        QTRY_VERIFY(shows(u"There are more criteria"_s));
        QVERIFY(shows(u"A criterion no longer applies"_s));
        QVERIFY(shows(u"Set to something this version of the app doesn’t know. It stays as it is."_s));
        QVERIFY(!named(u"people"_s)->isEnabled());
        QVERIFY(named(u"places"_s)->isEnabled());

        later.criteria.newer = true;
        askCriteria(later);
        QTRY_VERIFY(shows(u"Made with a newer version"_s));
        QVERIFY(!named(u"places"_s)->isVisible());
        QVERIFY(!button(u"Save"_s)->isEnabled());
    }

    void withoutTheServerItSaysSoAndTriesAgain()
    {
        QMetaObject::invokeMethod(m_dialog, "askNew");
        settle();
        QCOMPARE(m_form->status(), SmartAlbumForm::Status::Failed);
        QTRY_VERIFY(shows(PhotoLibrary::describeLive(m_form->problem())));
        QVERIFY(!named(u"smartName"_s)->isVisible());
        const HeldWorkers held(*m_library);
        click(button(u"Try Again"_s));
        QTRY_COMPARE(m_form->status(), SmartAlbumForm::Status::Asking);
    }

    void othersSeeItOnlyOnceTheUserAccepts()
    {
        auto favourites = criteria();
        favourites.criteria.favourites = true;
        askCriteria(favourites);
        emit m_form->acceptanceNeeded();
        QTRY_VERIFY(shows(u"Share photos you haven’t seen yet?"_s));
        QVERIFY(!m_form->busy());
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!shows(u"Share photos you haven’t seen yet?"_s));
        QVERIFY(!m_form->busy());
        QVERIFY(m_dialog->property("visible").toBool());

        emit m_form->failed(PhotoLibrary::Problem::AlbumNotShareable, {});
        QTRY_VERIFY(shows(u"An album that others see can’t leave people or places out."_s));
        // Another try starts without it.
        {
            const HeldWorkers held(*m_library);
            click(button(u"Save"_s));
            QTRY_VERIFY(!shows(u"An album that others see can’t leave people or places out."_s));
        }
        settle();
        QTRY_VERIFY(m_dialog->property("failure").toString() != QString());
        QVERIFY(m_dialog->property("visible").toBool());
    }

    void whatIsSavedClosesAndTellsOfANewAlbumAlone()
    {
        QSignalSpy created(m_dialog, SIGNAL(created(QString, QString)));
        askNew(1);
        named(u"smartName"_s)->setProperty("text", u" Lake "_s);
        emit m_form->saved(personId(1));
        QTRY_VERIFY(!m_dialog->property("visible").toBool());
        QCOMPARE(created.count(), 1);
        QCOMPARE(created.first(), (QVariantList{personId(1), u"Lake"_s}));

        askCriteria(criteria());
        emit m_form->saved(personId(1));
        QTRY_VERIFY(!m_dialog->property("visible").toBool());
        QCOMPARE(created.count(), 1);
    }

private:
    // Until what was asked is answered, which here is a refusal.
    void settle()
    {
        QVERIFY(m_library->workers().waitForDone(10'000));
        QCoreApplication::processEvents();
    }

    void askNew(int people)
    {
        QMetaObject::invokeMethod(m_dialog, "askNew");
        settle();
        m_form->setChoices(choices(people));
        m_form->setCriteria(criteria());
        QTRY_VERIFY(named(u"smartName"_s)->isVisible());
    }

    void askCriteria(const elea::bridge::CriteriaResult &result)
    {
        QMetaObject::invokeMethod(m_dialog, "askCriteria",
                                  Q_ARG(QVariant, (QVariantMap{{u"id"_s, personId(99)}, {u"name"_s, u"Lake"_s}})));
        settle();
        m_form->setChoices(choices(1));
        m_form->setCriteria(result);
        QTRY_VERIFY(shows(u"Criteria of “Lake”"_s));
    }

    static QList<QQuickItem *> below(QQuickItem *root)
    {
        QList<QQuickItem *> found;
        for (QQuickItem *child : root->childItems())
            found << child << below(child);
        return found;
    }

    bool shows(const QString &text) const
    {
        return std::ranges::any_of(below(m_window->contentItem()), [&text](const QQuickItem *item) {
            return item->inherits("QQuickText") && item->isVisible() && item->property("text") == text;
        });
    }

    QQuickItem *find(const char *property, const QString &value) const
    {
        for (QQuickItem *item : below(m_window->contentItem())) {
            if (item->property(property) == value && (item->inherits("QQuickControl") || item->inherits("QQuickTextField")))
                return item;
        }
        qFatal("Nothing with the %s %s", property, qPrintable(value));
    }

    QQuickItem *button(const QString &text) const { return find("text", text); }
    QQuickItem *named(const QString &name) const { return find("objectName", name); }

    void click(QQuickItem *item) const
    {
        QTRY_VERIFY(item->isVisible() && item->isEnabled());
        // A dialog moves while it appears.
        QTest::qWait(300);
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {},
                          item->mapToScene(QPointF(item->width() / 2, item->height() / 2)).toPoint());
    }

    QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
    QObject *m_dialog = nullptr;
    SmartAlbumForm *m_form = nullptr;
};

QTEST_MAIN(TestSmartAlbumDialog)
#include "tst_smartalbumdialog.moc"
