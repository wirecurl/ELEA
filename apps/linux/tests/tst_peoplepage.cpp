#include "photolibrary.h"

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

    void saysWhatAnEmptyPageIsFor()
    {
        QTRY_VERIFY(texts().contains(u"Here you find the people the server recognises in your photos."_s));
    }

private:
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
        for (QQuickItem *item : visibleItems()) {
            if ((item->property("text").toString() == name && item->property("down").isValid())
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
