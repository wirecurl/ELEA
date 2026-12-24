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

QVariantMap person(const QString &id, const QString &name, int count, bool hidden = false)
{
    return {{u"id"_s, id},         {u"name"_s, name},     {u"favorite"_s, false}, {u"hidden"_s, hidden},
            {u"shared"_s, false}, {u"count"_s, count}, {u"cover"_s, QString()}};
}

} // namespace

// The page of people on a list the test sets.
class TestPeoplePage : public QObject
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
        m_window->resize(1200, 900);
        QQmlComponent component(m_engine.get());
        component.setData("import Elea\nPeoplePage { width: 1200; height: 900; onElea: true; people: [] }", {});
        m_page.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_page, qPrintable(component.errorString()));
        m_page->setParentItem(m_window->contentItem());
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
    }

    void cleanup()
    {
        m_page.reset();
        m_window.reset();
        m_engine.reset();
        m_library.reset();
    }

    void showsThoseWithoutANameAfterTheOthersAndTheHiddenOnesOnRequest()
    {
        m_page->setProperty("people", QVariantList{person(u"ada"_s, u"Ada"_s, 7), person(u"carl"_s, u"Carl"_s, 2, true),
                                                   person(u"someone"_s, {}, 1)});
        QTRY_COMPARE(captions(), QStringList({u"Ada"_s, u"Unnamed"_s}));
        QVERIFY(texts().contains(u"7 photo(s)"_s) && texts().contains(u"1 photo(s)"_s) && texts().contains(u"1 person(s)"_s));

        press(u"Show 1 hidden people"_s);
        QTRY_COMPARE(captions(), QStringList({u"Ada"_s, u"Unnamed"_s, u"Carl"_s}));
        press(u"Leave out hidden people"_s);
        QTRY_COMPARE(captions(), QStringList({u"Ada"_s, u"Unnamed"_s}));
    }

    void namesTheLibraryOnlyWhileOneIsLeftOut()
    {
        auto *button = m_page->findChild<QQuickItem *>(u"libraryFilterButton"_s);
        QVERIFY(button);
        QQmlComponent component(m_engine.get());
        component.setData("import Elea\nLibraryFilterButton {}", {});
        const std::unique_ptr<QQuickItem> ofPhotos(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(ofPhotos, qPrintable(component.errorString()));
        ofPhotos->setParentItem(m_window->contentItem());
        m_library->setLibraryFilter(PhotoLibrary::LibraryFilter::Shared);
        QVERIFY(!button->isVisible());
        QVERIFY(!ofPhotos->isVisible());

        // As with a shared library, which nobody has who is not signed in. The library takes back the choice then, but
        // not before the next turn of the event loop.
        button->setProperty("hasChoice", true);
        ofPhotos->setProperty("hasChoice", true);
        QVERIFY(button->isVisible());
        QCOMPARE(button->property("tip").toString(), u"Shared Library"_s);
        QCOMPARE(button->property("iconName").toString(), u"people"_s);
        QCOMPARE(button->property("text").toString(), QString());
        QVERIFY(button->property("fill").value<QColor>().alpha() > 0);
        QCOMPARE(ofPhotos->property("text").toString(), u"Shared Library"_s);
        m_library->setLibraryFilter(PhotoLibrary::LibraryFilter::Personal);
        QCOMPARE(button->property("iconName").toString(), u"person"_s);
        m_library->setLibraryFilter(PhotoLibrary::LibraryFilter::All);
        QVERIFY(!button->isVisible());
        QVERIFY(ofPhotos->isVisible());
    }

    void showsThoseWithoutANameOnImmichOnRequest()
    {
        m_page->setProperty("onElea", false);
        m_page->setProperty("people", QVariantList{person(u"ada"_s, u"Ada"_s, 0), person(u"someone"_s, {}, 0)});
        QTRY_COMPARE(captions(), QStringList({u"Ada"_s}));
        QVERIFY2(!texts().contains(u"0 photo(s)"_s), "Immich does not say how many");
        press(u"Show 1 unnamed people"_s);
        QTRY_COMPARE(captions(), QStringList({u"Ada"_s, u"Unnamed"_s}));
    }

    void opensAPerson()
    {
        m_page->setProperty("people", QVariantList{person(u"ada"_s, u"Ada"_s, 7)});
        QTRY_COMPARE(captions(), QStringList({u"Ada"_s}));
        QSignalSpy opened(m_page.get(), SIGNAL(opened(int, QString, QString)));
        press(u"Ada"_s);
        QTRY_COMPARE(opened.count(), 1);
        QCOMPARE(opened[0].mid(1), QVariantList({u"ada"_s, u"Ada"_s}));
    }

    void saysWhyThePageIsEmpty()
    {
        const QString expected = u"Here you find the people the server recognises in your photos, once a few show them."_s;
        QTRY_VERIFY(texts().contains(expected));
        answer(false, false);
        QTRY_VERIFY(texts().contains(u"The server doesn’t look for the people in the photos. An administrator can have it do so."_s));
        answer(false, true);
        QTRY_VERIFY(texts().contains(u"The server doesn’t look for the people in the photos. You can have it do so in the web app, "
                                     "under Administration."_s));
        answer(true, true);
        QTRY_VERIFY(texts().contains(expected));

        m_page->setProperty("people", QVariantList{person(u"carl"_s, u"Carl"_s, 2, true)});
        answer(false, false);
        QTRY_VERIFY(texts().contains(u"Everybody here is hidden."_s));
    }

    void offersTheSuggestionsWhileThereAreSome()
    {
        QVERIFY(!texts().contains(u"2 suggestion(s)"_s));
        answer(true, false, 2);
        QTRY_VERIFY(texts().contains(u"2 suggestion(s)"_s));
        QSignalSpy review(m_page.get(), SIGNAL(reviewRequested()));
        press(u"2 suggestion(s)"_s);
        QCOMPARE(review.count(), 1);
        answer(true, false, 0);
        QTRY_VERIFY(std::ranges::none_of(texts(), [](const QString &text) { return text.contains(u"suggestion"_s); }));
    }

    void worksWithTheKeyboard()
    {
        m_page->setProperty("people", QVariantList{person(u"ada"_s, u"Ada"_s, 7), person(u"someone"_s, {}, 1)});
        QTRY_COMPARE(captions(), QStringList({u"Ada"_s, u"Unnamed"_s}));
        m_page->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QTRY_VERIFY(m_window->activeFocusItem()->property("visualFocus").toBool());
        QSignalSpy opened(m_page.get(), SIGNAL(opened(int, QString, QString)));
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QTRY_COMPARE(opened.count(), 1);
        QCOMPARE(opened[0][1].toString(), u"someone"_s);

        QTest::keyClick(m_window.get(), Qt::Key_F10, Qt::ShiftModifier);
        QTRY_VERIFY(texts().contains(u"Add name…"_s) && texts().contains(u"Hide"_s));
        QVERIFY2(!texts().contains(u"Remove name"_s), "there is none");
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!texts().contains(u"Hide"_s));

        // Who is who in an Immich library is up to Immich.
        m_page->setProperty("onElea", false);
        m_page->setProperty("showUnnamed", true);
        QTRY_COMPARE(captions(), QStringList({u"Ada"_s, u"Unnamed"_s}));
        QTest::keyClick(m_window.get(), Qt::Key_F10, Qt::ShiftModifier);
        QVERIFY(!texts().contains(u"Hide"_s));
    }

private:
    void answer(bool enabled, bool admin, std::uint32_t suggestions = 0)
    {
        auto *people = m_page->findChild<People *>();
        QVERIFY(people);
        elea::bridge::PeopleStatus status{};
        status.enabled = enabled;
        status.admin = admin;
        status.suggestions = suggestions;
        people->setSearch(status);
    }

    QList<QQuickItem *> visibleItems() const
    {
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

    QStringList texts() const
    {
        QStringList found;
        for (const QQuickItem *item : visibleItems()) {
            const QString text = item->property("text").toString();
            if (!text.isEmpty())
                found.append(text);
        }
        return found;
    }

    // Of the cards, in the order of the grid.
    QStringList captions() const
    {
        QList<QQuickItem *> cards = visibleItems();
        cards.removeIf([](const QQuickItem *item) { return !item->property("caption").isValid(); });
        std::ranges::sort(cards, {}, [](const QQuickItem *item) {
            const QPointF place = item->mapToScene({});
            return std::pair(place.y(), place.x());
        });
        QStringList found;
        for (const QQuickItem *card : cards)
            found.append(card->property("caption").toString());
        return found;
    }

    void press(const QString &name)
    {
        // The buttons of the header make room for one that just appeared.
        QTest::qWait(50);
        for (QQuickItem *item : visibleItems()) {
            if (((item->property("text").toString() == name || item->property("tip").toString() == name) && item->property("down").isValid())
                || item->property("caption").toString() == name) {
                const QPointF centre = item->mapToScene(QPointF(item->width() / 2, item->height() / 2));
                QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, centre.toPoint());
                return;
            }
        }
        QFAIL(qPrintable(name + u" is not among "_s + texts().join(u'|')));
    }

    QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_page;
};

QTEST_MAIN(TestPeoplePage)
#include "tst_peoplepage.moc"
