#include "albummembers.h"
#include "heldworkers.h"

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

const QString lakeId = u"0199c2a4-0000-7000-8000-000000000001"_s;
const QString benId = u"0199c2a4-0000-7000-8000-00000000000b"_s;

QVariantMap lake(bool own, bool smart)
{
    return {{u"id"_s, lakeId}, {u"name"_s, u"Lake"_s}, {u"own"_s, own}, {u"smart"_s, smart}};
}

} // namespace

// The dialogs about whole albums, on members the test sets.
class TestAlbumActions : public QObject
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
        m_window->resize(1000, 900);
        QQmlComponent component(m_engine.get());
        component.setData("import Elea\nAlbumActions { width: 1000; height: 900 }", {});
        m_root.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_members = m_root->findChild<AlbumMembers *>();
        QVERIFY(m_members);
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

    void theOwnerDecides()
    {
        showSharing(lake(true, false), sharing(true, true));
        QVERIFY(shows(u"Share “Lake”"_s));
        QVERIFY(shows(u"You  ·  Owner"_s));
        QVERIFY(shows(u"Added 3 item(s)"_s));
        QCOMPARE(named(u"role"_s)->property("currentValue").toBool(), true);
        QVERIFY(tipped(u"Share with somebody…"_s)->isVisible());
        QVERIFY(named(u"downloads"_s)->isVisible());
    }

    void sharingWithNobodyYetBeginsWithAWord()
    {
        auto nobody = sharing(true, true);
        nobody.members.clear();
        QMetaObject::invokeMethod(m_root.get(), "askSharing", Q_ARG(QVariant, lake(true, false)));
        settle();
        m_members->setSharing(nobody);
        QTRY_VERIFY(shows(u"Nobody else sees this album."_s));
        QVERIFY(!tipped(u"Share with somebody…"_s)->isVisible());
        QVERIFY(button(u"Share with somebody…"_s)->isVisible());
        // One filled button at a time.
        QVERIFY(button(u"Done"_s)->property("fill") != button(u"Share with somebody…"_s)->property("fill"));
    }

    void onItsPageAnAlbumOffersToPickInsteadOfItsLinks()
    {
        QQmlComponent component(m_engine.get());
        component.setData("import Elea\nAlbumActionsMenu { actions: AlbumActions {} }", {});
        const std::unique_ptr<QObject> menu(component.create());
        QVERIFY2(menu, qPrintable(component.errorString()));
        menu->setProperty("parent", QVariant::fromValue(m_window->contentItem()));
        menu->setProperty("album", lake(true, false));
        QMetaObject::invokeMethod(menu.get(), "open");
        QTRY_VERIFY(shows(u"Links…"_s));
        QVERIFY(!shows(u"Select"_s));

        menu->setProperty("onPage", true);
        menu->setProperty("canPick", true);
        QTRY_VERIFY(shows(u"Select"_s) && !shows(u"Links…"_s));
        QSignalSpy picks(menu.get(), SIGNAL(pickRequested()));
        click(button(u"Select"_s));
        QCOMPARE(picks.count(), 1);
    }

    void whatTheServerRefusesIsNotShownAsDone()
    {
        showSharing(lake(true, false), sharing(true, true));
        // The change and the reading again after it both fail, as nobody is signed in.
        QSignalSpy failed(m_members, &AlbumMembers::failed);
        QQuickItem *downloads = named(u"downloads"_s);
        {
            const HeldWorkers held(*m_library);
            click(downloads);
            QTRY_VERIFY(m_members->busy());
            QVERIFY(!downloads->isEnabled());
        }
        QVERIFY(failed.wait());
        QTRY_VERIFY(shows(PhotoLibrary::describeLive(m_members->problem())));
        QVERIFY(!tipped(u"Share with somebody…"_s)->isVisible());

        m_members->setSharing(sharing(true, true));
        QTRY_VERIFY(downloads->isVisible());
        QCOMPARE(downloads->property("checked").toBool(), false);
        QVERIFY(downloads->isEnabled());
    }

    void stoppingAsksAndSaysWhatGoesToo()
    {
        showSharing(lake(true, false), sharing(true, true));
        QSignalSpy busy(m_members, &AlbumMembers::busyChanged);
        click(tipped(u"Stop sharing with Ben"_s));
        QTRY_VERIFY(shows(u"Stop sharing with Ben?"_s));
        QVERIFY(shows(u"Ben no longer sees the album. 3 item(s) they added leave it too and stay in their library."_s));
        QCOMPARE(busy.count(), 0);
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!shows(u"Stop sharing with Ben?"_s));
        QCOMPARE(busy.count(), 0);
    }

    void aMemberSeesWhoIsInItAndDecidesNothing()
    {
        auto members = sharing(false, false);
        members.owner = {rust::String("Clara"), false};
        members.members.front().is_user = true;
        showSharing(lake(false, false), members);
        QVERIFY(shows(u"Who is in “Lake”"_s));
        QVERIFY(shows(u"You  ·  Can look and add  ·  Added 3 item(s)"_s));
        QVERIFY(!named(u"role"_s)->isVisible());
        QVERIFY(!named(u"downloads"_s)->isVisible());
        QVERIFY(!tipped(u"Share with somebody…"_s)->isVisible());
        QVERIFY(!tipped(u"Stop sharing with Ben"_s)->isVisible());
    }

    void aSmartAlbumThatLeavesSomethingOutIsNotShared()
    {
        showSharing(lake(true, true), sharing(true, true));
        QVERIFY(shows(u"This album fills itself"_s));
        QVERIFY(shows(u"Can look and add  ·  Added 3 item(s)"_s));
        QVERIFY(!named(u"role"_s)->isVisible());

        m_members->setSharing(sharing(true, false));
        QTRY_VERIFY(shows(u"This album can’t be shared"_s));
        QVERIFY(!tipped(u"Share with somebody…"_s)->isVisible());
        QVERIFY(tipped(u"Stop sharing with Ben"_s)->isVisible());
    }

    void aSmartAlbumAsksBeforeItShowsWhatComesLater()
    {
        showSharing(lake(true, true), sharing(true, true));
        click(tipped(u"Share with somebody…"_s));
        settle();
        elea::bridge::PeopleResult people{};
        people.people.push_back({rust::String(benId.toStdString()), rust::String("Dora")});
        m_members->setCandidates(people);
        QTRY_VERIFY(shows(u"Dora"_s));
        // Nobody can add to it, so there is nothing to choose.
        QVERIFY(!shows(u"What they can do"_s));
        QVERIFY(!button(u"Share"_s)->isEnabled());
        click(button(u"Dora"_s));
        QSignalSpy busy(m_members, &AlbumMembers::busyChanged);
        click(button(u"Share"_s));
        QTRY_VERIFY(shows(u"Share photos you haven’t seen yet?"_s));
        QCOMPARE(busy.count(), 0);
    }

    void leavingAsksAndTellsWhyItFailed()
    {
        QSignalSpy told(m_root.get(), SIGNAL(told(QString)));
        QSignalSpy gone(m_root.get(), SIGNAL(gone(QString)));
        QMetaObject::invokeMethod(m_root.get(), "askLeave", Q_ARG(QVariant, lake(false, false)));
        QTRY_VERIFY(shows(u"Leave “Lake”?"_s));
        QVERIFY(!m_members->busy());
        QTRY_VERIFY(button(u"Leave"_s)->isVisible());
        click(button(u"Leave"_s));
        QTRY_COMPARE(told.count(), 1);
        QCOMPARE(gone.count(), 0);
    }

    void deletingAsksAndSaysWhatStays()
    {
        QVariantMap album = lake(true, false);
        album[u"members"_s] = 0;
        QMetaObject::invokeMethod(m_root.get(), "askDelete", Q_ARG(QVariant, album));
        const QString stays = u"The album is removed for good. Its photos and videos stay in the library."_s;
        QTRY_VERIFY(shows(u"Delete “Lake”?"_s));
        QVERIFY(shows(stays));
        QSignalSpy gone(m_root.get(), SIGNAL(gone(QString)));
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!shows(u"Delete “Lake”?"_s));

        album[u"members"_s] = 2;
        QMetaObject::invokeMethod(m_root.get(), "askDelete", Q_ARG(QVariant, album));
        QTRY_VERIFY(shows(stays + u" The people it is shared with lose it too."_s));
        QCOMPARE(gone.count(), 0);
    }

    void anAlbumThatWasNotDeletedIsNotGone()
    {
        QSignalSpy gone(m_root.get(), SIGNAL(gone(QString)));
        QMetaObject::invokeMethod(m_root.get(), "askDelete", Q_ARG(QVariant, lake(true, false)));
        QTRY_VERIFY(shows(u"Delete “Lake”?"_s));
        // Nobody is signed in, so nothing is deleted.
        click(button(u"Delete album"_s));
        QTRY_VERIFY(!shows(u"Delete “Lake”?"_s));
        QCOMPARE(gone.count(), 0);
    }

    void aNameIsNeverEmpty()
    {
        QMetaObject::invokeMethod(m_root.get(), "askNewName", Q_ARG(QVariant, lake(true, false)));
        QTRY_VERIFY(button(u"Rename"_s)->isVisible());
        QVERIFY(button(u"Rename"_s)->isEnabled());
        QTRY_COMPARE(m_window->activeFocusItem()->property("selectedText").toString(), u"Lake"_s);
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QTRY_VERIFY(!button(u"Rename"_s)->isEnabled());
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QVERIFY(button(u"Rename"_s)->isVisible());
    }

    void anAlbumThatWasNotMadeIsNotOpened()
    {
        QSignalSpy created(m_root.get(), SIGNAL(created(QString, QString)));
        QSignalSpy failed(m_library.get(), &PhotoLibrary::changeFailed);
        QMetaObject::invokeMethod(m_root.get(), "askName");
        QTRY_VERIFY(button(u"Create"_s)->isVisible());
        QTest::keyClick(m_window.get(), Qt::Key_X);
        click(button(u"Create"_s));
        QTRY_COMPARE(failed.count(), 1);
        QCOMPARE(created.count(), 0);
    }

private:
    static elea::bridge::AlbumSharing sharing(bool own, bool shareable)
    {
        elea::bridge::AlbumSharing sharing{};
        sharing.owner = {rust::String("Anna"), own};
        sharing.members.push_back({rust::String(benId.toStdString()), rust::String("Ben"), false, true, 3});
        sharing.shareable = shareable;
        return sharing;
    }

    // Until what was asked is answered, which here is a refusal.
    void settle()
    {
        QVERIFY(m_library->workers().waitForDone(10'000));
        QCoreApplication::processEvents();
    }

    void showSharing(const QVariantMap &album, const elea::bridge::AlbumSharing &sharing)
    {
        QMetaObject::invokeMethod(m_root.get(), "askSharing", Q_ARG(QVariant, album));
        settle();
        m_members->setSharing(sharing);
        QTRY_VERIFY(shows(u"Ben"_s));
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

    // One that shows, if there are several.
    QQuickItem *find(const char *property, const QString &value) const
    {
        QQuickItem *hidden = nullptr;
        for (QQuickItem *item : below(m_window->contentItem())) {
            if (item->property(property) != value || !item->inherits("QQuickControl"))
                continue;
            if (item->isVisible())
                return item;
            hidden = item;
        }
        if (!hidden)
            qFatal("Nothing with the %s %s", property, qPrintable(value));
        return hidden;
    }

    QQuickItem *button(const QString &text) const { return find("text", text); }
    QQuickItem *tipped(const QString &tip) const { return find("tip", tip); }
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
    AlbumMembers *m_members = nullptr;
};

QTEST_MAIN(TestAlbumActions)
#include "tst_albumactions.moc"
