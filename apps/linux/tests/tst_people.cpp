#include "people.h"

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

elea::bridge::PersonSummary summary(const char *id, const char *name, std::uint32_t count)
{
    elea::bridge::PersonSummary person{};
    person.id = id;
    person.name = name;
    person.count = count;
    return person;
}

QVariantMap person(const QString &id, const QString &name)
{
    return {{u"id"_s, id}, {u"name"_s, name}, {u"hidden"_s, false}, {u"shared"_s, false}, {u"count"_s, 1}, {u"cover"_s, QString()}};
}

elea::bridge::PeopleSuggestions suggestions()
{
    elea::bridge::PeopleSuggestions answer{};
    elea::bridge::SuggestedFaces faces{};
    faces.person = summary("bea", "Bea", 7);
    faces.faces.push_back("f1");
    faces.faces.push_back("f2");
    faces.faces.push_back("f3");
    faces.count = 9;
    answer.faces.push_back(faces);
    answer.alike.push_back({summary("someone", "", 9), summary("ada", "Ada", 2)});
    return answer;
}

} // namespace

// What People holds, and the dialog and the page that ask about them, on what the test sets.
class TestPeople : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        // The library the views reach as a singleton; nobody is signed in to it.
        QVERIFY(m_directory.isValid());
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
        m_engine = std::make_unique<QQmlEngine>();
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(1000, 1200);
        QQmlComponent component(m_engine.get());
        component.setData(R"(
            import QtQuick
            import Elea
            Item {
                property alias dialog: dialog
                property alias review: review
                width: 1000
                height: 1200
                People { id: names }
                ReviewPage { id: review; anchors.fill: parent; backTitle: "People" }
                PersonDialog { id: dialog; names: names }
            })",
                          {});
        m_root.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_dialog = m_root->property("dialog").value<QObject *>();
        m_review = m_root->property("review").value<QQuickItem *>();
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

    void comparesNamesAsAReaderDoes_data()
    {
        QTest::addColumn<QString>("name");
        QTest::addColumn<QString>("folded");
        QTest::newRow("case") << u"ADA"_s << u"ada"_s;
        QTest::newRow("accents") << u" Zoë "_s << u"zoe"_s;
        QTest::newRow("composed or not") << u"Zoë"_s << u"zoe"_s;
        QTest::newRow("no Latin letters") << u"Анна"_s << u"анна"_s;
    }

    void comparesNamesAsAReaderDoes()
    {
        QFETCH(QString, name);
        QTEST(People::fold(name), "folded");
    }

    void keepsTheLastAnswerWhenAskingFails()
    {
        People people;
        elea::bridge::PeopleStatus search{};
        search.enabled = true;
        search.suggestions = 3;
        people.setSearch(search);
        QCOMPARE(people.status(), People::Status::Ready);
        QVERIFY(people.searching() && !people.admin());

        elea::bridge::PeopleStatus unreachable{};
        unreachable.error = elea::bridge::ErrorKind::Offline;
        people.setSearch(unreachable);
        QCOMPARE(people.status(), People::Status::Failed);
        QCOMPARE(people.problem(), PhotoLibrary::Problem::Offline);
        QVERIFY(people.searching());
        QCOMPARE(people.suggestionCount(), 3);
    }

    void aDecisionThatCannotBeKeptIsTold()
    {
        People people;
        QVERIFY(!people.merge(u"ada"_s, u"bea"_s).isValid());
        people.setLibrary(m_library.get());
        QSignalSpy failed(m_library.get(), &PhotoLibrary::changeFailed);
        QVERIFY(!people.rename(u"ada"_s, u"Bea"_s).isValid());
        QCOMPARE(failed.count(), 1);
        QVERIFY(!people.setCover(u"ada"_s, u"f1"_s));
        QCOMPARE(failed.count(), 2);
        QVERIFY(!people.find(u"ada"_s).isValid());
    }

    void takesANewNameAtOnce()
    {
        ask({person(u"ada"_s, u"Ada"_s)});
        QSignalSpy named(m_dialog, SIGNAL(nameChosen(QString)));
        QVERIFY2(!enabled(u"Save"_s), "nothing is typed yet");
        type("Cleo ");
        press(u"Save"_s);
        QTRY_COMPARE(named.count(), 1);
        QCOMPARE(named[0][0].toString(), u"Cleo"_s);
    }

    void asksWhetherANameSomebodyHasMeansThem()
    {
        ask({person(u"ada"_s, u"Ada"_s), person(u"other"_s, u"ada"_s), person(u"adam"_s, u"Adam"_s)});
        QSignalSpy chosen(m_dialog, SIGNAL(personChosen(QVariant)));
        QSignalSpy named(m_dialog, SIGNAL(nameChosen(QString)));
        type("ADA");
        press(u"Save"_s);
        QTRY_VERIFY(shows(u"Is it the same Ada?"_s));
        QCOMPARE(chosen.count() + named.count(), 0);
        QVERIFY2(!shows(u"Adam"_s), "Adam is somebody else");
        press(u"Somebody else with this name"_s);
        QTRY_COMPARE(named.count(), 1);
        QCOMPARE(named[0][0].toString(), u"ADA"_s);

        ask({person(u"ada"_s, u"Ada"_s), person(u"other"_s, u"ada"_s)});
        type("ada");
        press(u"Save"_s);
        QTRY_VERIFY(shows(u"Same person"_s));
        press(u"ada"_s);
        press(u"Same person"_s);
        QTRY_COMPARE(chosen.count(), 1);
        QCOMPARE(chosen[0][0].toMap().value(u"id"_s).toString(), u"other"_s);
    }

    void takesSomebodyFromTheListByKeyboard()
    {
        ask({person(u"ada"_s, u"Ada"_s), person(u"bea"_s, u"Bea"_s)});
        QSignalSpy chosen(m_dialog, SIGNAL(personChosen(QVariant)));
        QTest::keyClick(m_window.get(), Qt::Key_Down);
        QTest::keyClick(m_window.get(), Qt::Key_Down);
        QTest::keyClick(m_window.get(), Qt::Key_Down);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QTRY_COMPARE(chosen.count(), 1);
        QCOMPARE(chosen[0][0].toMap().value(u"id"_s).toString(), u"bea"_s);

        // Two people never become one without being asked.
        m_dialog->setProperty("confirms", true);
        ask({person(u"ada"_s, u"Ada"_s), person(u"bea"_s, u"Bea"_s)});
        QTest::keyClick(m_window.get(), Qt::Key_Down);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QTRY_VERIFY(shows(u"Is it the same Ada?"_s));
        QVERIFY(!shows(u"Somebody else with this name"_s));
        QCOMPARE(chosen.count(), 1);
    }

    void reviewsWhatTheServerIsNotSureAbout()
    {
        auto *people = m_review->findChild<People *>();
        QVERIFY(people);
        people->setSuggestions(suggestions());
        QTRY_VERIFY(shows(u"One and the same?"_s));
        QVERIFY(shows(u"Is this Bea?"_s) && shows(u"9 similar face(s)"_s));
        QVERIFY(shows(u"Yes, all 3"_s) && shows(u"No, none of the 3"_s));

        press(u"Face 2"_s);
        QTRY_VERIFY(shows(u"Yes, the 1 chosen"_s));
        // Another answer changed the list meanwhile, which keeps what was picked.
        people->setSuggestions(suggestions());
        QTRY_VERIFY(shows(u"No, not the 1 chosen"_s));
        press(u"Face 2"_s);
        QTRY_VERIFY(shows(u"Yes, all 3"_s));

        // Nobody is signed in, so nothing is decided and the question stays.
        QSignalSpy failed(m_library.get(), &PhotoLibrary::changeFailed);
        press(u"Yes, merge"_s);
        QCOMPARE(failed.count(), 1);
        QVERIFY(enabled(u"Yes, merge"_s));

        people->setSuggestions({});
        QTRY_VERIFY(shows(u"Nothing to review"_s));
        elea::bridge::PeopleSuggestions unreachable{};
        unreachable.error = elea::bridge::ErrorKind::Offline;
        people->setSuggestions(unreachable);
        QTRY_VERIFY(!shows(u"Nothing to review"_s));
        QVERIFY(shows(m_library->describeLive(PhotoLibrary::Problem::Offline)));
    }

private:
    void ask(const QVariantList &people)
    {
        m_dialog->setProperty("people", people);
        QMetaObject::invokeMethod(m_dialog, "open");
        QTRY_VERIFY(m_dialog->property("opened").toBool());
        QTRY_VERIFY(m_window->activeFocusItem() && m_window->activeFocusItem()->inherits("QQuickTextField"));
    }

    void type(const char *text)
    {
        for (; *text; ++text)
            QTest::keyClick(m_window.get(), *text);
    }

    QList<QQuickItem *> visibleItems() const
    {
        // The topmost first.
        QList<QQuickItem *> found;
        QList<QQuickItem *> open{m_window->contentItem()};
        while (!open.isEmpty()) {
            QQuickItem *item = open.takeLast();
            if (!item->isVisible())
                continue;
            found.append(item);
            open.append(item->childItems());
        }
        return found;
    }

    bool shows(const QString &text) const
    {
        const auto items = visibleItems();
        return std::ranges::any_of(items, [&](const QQuickItem *item) { return item->property("text").toString() == text; });
    }

    // The topmost button with this text or accessible name; nullptr without one.
    QQuickItem *button(const QString &name) const
    {
        for (QQuickItem *item : visibleItems()) {
            if (item->property("down").isValid() && (item->property("text").toString() == name || accessibleName(item) == name))
                return item;
        }
        return nullptr;
    }

    static QString accessibleName(const QQuickItem *item)
    {
        for (const QObject *child : item->children()) {
            if (child->inherits("QQuickAccessibleAttached"))
                return child->property("name").toString();
        }
        return {};
    }

    bool enabled(const QString &name) const
    {
        const QQuickItem *item = button(name);
        return item && item->isEnabled();
    }

    void press(const QString &name)
    {
        QQuickItem *item = button(name);
        QVERIFY2(item && item->isEnabled(), qPrintable(name));
        // A dialog moves while it opens.
        const auto place = [item] { return item->mapToScene(QPointF(item->width() / 2, item->height() / 2)); };
        QPointF centre;
        do {
            centre = place();
            QTest::qWait(50);
        } while (centre != place());
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, centre.toPoint());
    }

    QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
    QObject *m_dialog = nullptr;
    QQuickItem *m_review = nullptr;
};

QTEST_MAIN(TestPeople)
#include "tst_people.moc"
