#include "albumlinks.h"
#include "heldworkers.h"

#include <QClipboard>
#include <QGuiApplication>
#include <QMimeData>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QTimeZone>
#include <QtQml/QQmlExtensionPlugin>

#include <algorithm>
#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

namespace {

const QString lakeId = u"0199c2a4-0000-7000-8000-000000000001"_s;
const QString linkId = u"0199c2a4-0000-7000-8000-00000000000a"_s;
const QString address = u"https://photos.example/s/token"_s;
const QString refused =
    u"Guests can’t add photos on this server. An administrator can allow it in the browser."_s;
const QString whereGuestsWait = u"From guests"_s;

QVariantMap lake(bool smart = false, int members = 0)
{
    return {{u"id"_s, lakeId}, {u"name"_s, u"Lake"_s}, {u"own"_s, true}, {u"smart"_s, smart}, {u"members"_s, members}};
}

qint64 noonOf(QDate day)
{
    return day.startOfDay().addSecs(12 * 60 * 60).toSecsSinceEpoch();
}

QString text(QDate day)
{
    return AlbumLinks::dayText(day.toString(Qt::ISODate));
}

elea::bridge::AlbumLink link(const char *label, QDate created)
{
    elea::bridge::AlbumLink link{};
    link.id = rust::String(linkId.toStdString());
    link.label = rust::String(label);
    link.created_at = noonOf(created);
    link.access = elea::bridge::LinkAccess::View;
    return link;
}

elea::bridge::AlbumLinksResult links(std::initializer_list<elea::bridge::AlbumLink> links, bool shareable = true)
{
    elea::bridge::AlbumLinksResult result{};
    for (const auto &link : links)
        result.links.push_back(link);
    result.shareable = shareable;
    return result;
}

} // namespace

// The links of an album, and the dialogs on what the test has the server say.
class TestAlbumLinks : public QObject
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
        component.setData("import QtQuick\nimport Elea\nItem {\n width: 1000; height: 900\n"
                          " function ask(album: var) { dialog.ask(album) }\n AlbumLinksDialog { id: dialog }\n"
                          " property alias dialog: dialog\n}",
                          {});
        m_root.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_links = m_root->property("dialog").value<QObject *>()->findChild<AlbumLinks *>();
        QVERIFY(m_links);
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

    void tellsWhatEachLinkIs()
    {
        const QDate today = QDate::currentDate();
        auto open = link("Grandma", today);
        open.expires = true;
        open.expires_at = today.addDays(3).endOfDay().toSecsSinceEpoch();
        open.has_password = true;
        open.allows_downloads = true;
        auto exact = link("Ben", today);
        exact.allows_downloads = true;
        exact.gives_originals = true;
        auto over = link("", today.addDays(-9));
        over.expires = true;
        over.expires_at = today.addDays(-1).endOfDay().toSecsSinceEpoch();
        over.access = elea::bridge::LinkAccess::ViewAndAdd;
        auto adding = link("Party", today);
        adding.allows_downloads = true;
        adding.gives_originals = true;
        adding.access = elea::bridge::LinkAccess::Add;
        show(lake(), links({open, exact, over, adding}));

        const QString created = u"Created "_s + text(today);
        QVERIFY(shows(u"Grandma"_s));
        QVERIFY(shows(created + u"  ·  Expires "_s + text(today.addDays(3)) + u"  ·  Password  ·  Downloads"_s));
        QVERIFY(shows(created + u"  ·  Never expires  ·  Originals with place"_s));
        QVERIFY(shows(u"Link from "_s + text(today.addDays(-9))));
        QVERIFY(shows(u"Created "_s + text(today.addDays(-9)) + u"  ·  Expired "_s + text(today.addDays(-1))
                      + u"  ·  Guests can add"_s));
        // What guests do not see they cannot download.
        QVERIFY(shows(created + u"  ·  Never expires  ·  Only for adding"_s));
        QVERIFY(shows(whereGuestsWait));
        QVERIFY(!shows(refused));
        auto disabled = links({over});
        disabled.refuses_guests = true;
        m_links->setLinks(disabled);
        QTRY_VERIFY(shows(refused));
        // That concerns nobody whose links only show the album.
        disabled = links({open});
        disabled.refuses_guests = true;
        m_links->setLinks(disabled);
        QTRY_VERIFY(!shows(refused));
        QVERIFY(!shows(whereGuestsWait));
    }

    void leadsToWhatGuestsSent()
    {
        auto adding = link("Party", QDate::currentDate());
        adding.access = elea::bridge::LinkAccess::Add;
        show(lake(), links({adding}));
        auto *dialog = m_root->property("dialog").value<QObject *>();
        QSignalSpy asked(dialog, SIGNAL(guestsRequested()));
        click(named(u"guestsLink"_s));
        QCOMPARE(asked.size(), 1);
        QTRY_VERIFY(!dialog->property("visible").toBool());
    }

    void whatDoesNotFitIsStillWithinReach()
    {
        const QDate today = QDate::currentDate();
        const QString name = u"For the whole choir and everybody who came along to the summer concert by the lake"_s;
        show(lake(), links({link(qPrintable(name), today), link("Party", today), link("Grandma", today)}));
        const QList<QQuickItem *> items = below(m_window->contentItem());
        const auto label = std::ranges::find_if(items, [&name](const QQuickItem *item) {
            return item->inherits("QQuickText") && item->property("text") == name;
        });
        QVERIFY(label != items.end());
        QTRY_COMPARE((*label)->property("lineCount").toInt(), 2);
        QVERIFY(!(*label)->property("truncated").toBool());

        QTRY_VERIFY(!hasScrollBar());
        m_window->resize(1000, 340);
        QTRY_VERIFY(hasScrollBar());
    }

    void saysWhatALinkDoesNotShow()
    {
        const QString others =
            u"What others added to this shared album doesn’t show through a link, unless it is in your library too."_s;
        show(lake(false, 0), links({}));
        QVERIFY(shows(u"No links yet."_s));
        QVERIFY(!shows(others));
        QMetaObject::invokeMethod(m_root.get(), "ask", Q_ARG(QVariant, lake(false, 1)));
        QTRY_VERIFY(shows(others));
        // Of a smart album it shows whatever the owner sees in it.
        QMetaObject::invokeMethod(m_root.get(), "ask", Q_ARG(QVariant, lake(true, 1)));
        QTRY_VERIFY(!shows(others));
    }

    void anAlbumThatLeavesSomebodyOutGetsNoNewLink()
    {
        show(lake(true), links({link("Old", QDate::currentDate())}, false));
        QVERIFY(shows(u"This album can’t be shared"_s));
        QVERIFY(!button(u"New link…"_s)->isVisible());
        QVERIFY(button(u"Revoke…"_s)->isVisible());
        QVERIFY(button(u"Edit"_s)->isEnabled());
        m_links->setLinks(links({}));
        QTRY_VERIFY(shows(u"This album fills itself"_s));
        QVERIFY(button(u"New link…"_s)->isVisible());
    }

    void saysWhyThereIsNoList()
    {
        show(lake(), links({link("Grandma", QDate::currentDate())}));
        elea::bridge::AlbumLinksResult unknown{};
        unknown.error = elea::bridge::ErrorKind::AlbumGone;
        m_links->setLinks(unknown);
        QTRY_VERIFY(shows(u"The server doesn’t have this album yet, or no longer has it."_s));
        QVERIFY(!shows(u"Grandma"_s));
        QVERIFY(!shows(u"No links yet."_s));
        QVERIFY(!button(u"New link…"_s)->isVisible());

        unknown.error = elea::bridge::ErrorKind::Offline;
        m_links->setLinks(unknown);
        QTRY_VERIFY(shows(PhotoLibrary::describeLive(PhotoLibrary::Problem::Offline)));
        click(button(u"Try Again"_s));
        // Asked again, it says that nobody is signed in.
        QTRY_COMPARE(m_links->problem(), PhotoLibrary::Problem::Other);
    }

    void revokingAsksFirstAndTellsWhyItFailed()
    {
        show(lake(), links({link("Grandma", QDate::currentDate())}));
        QSignalSpy failed(m_links, &AlbumLinks::failed);
        QSignalSpy revoked(m_links, &AlbumLinks::revoked);
        click(button(u"Revoke…"_s));
        QTRY_VERIFY(shows(u"Revoke this link?"_s));
        QVERIFY(!m_links->busy());
        {
            const HeldWorkers held(*m_library);
            click(button(u"Revoke"_s));
            // Whoever closes the dialog has to know that the link is revoked.
            QTRY_VERIFY(m_links->busy());
            QVERIFY(!button(u"Done"_s)->isEnabled());
            QTest::keyClick(m_window.get(), Qt::Key_Escape);
            QVERIFY(shows(u"Grandma"_s));
        }
        QTRY_COMPARE(failed.count(), 1);
        QCOMPARE(revoked.count(), 0);
        QVERIFY(!m_links->busy());
        // Read again, it says that the link is still there.
        m_links->setLinks(links({link("Grandma", QDate::currentDate())}));
        QVERIFY(shows(u"Grandma"_s));
        QVERIFY(starts(PhotoLibrary::describeLive(PhotoLibrary::Problem::Other)));
    }

    void aNewLinkExpiresIn30DaysUnlessTheUserSaysOtherwise()
    {
        askNew(lake());
        const QDate today = QDate::currentDate();
        QTRY_VERIFY(named(u"label"_s)->hasActiveFocus());
        QCOMPARE(named(u"lastDay"_s)->property("day").toString(), today.addDays(30).toString(Qt::ISODate));
        QCOMPARE(named(u"lastDay"_s)->property("text").toString(), text(today.addDays(30)));
        QVERIFY(button(u"Create link"_s)->isEnabled());

        named(u"lastDay"_s)->setProperty("day", today.addDays(-1).toString(Qt::ISODate));
        QVERIFY(shows(u"Choose today or a later day."_s));
        QVERIFY(!button(u"Create link"_s)->isEnabled());
        named(u"lastDay"_s)->setProperty("day", today.toString(Qt::ISODate));
        QVERIFY(button(u"Create link"_s)->isEnabled());

        named(u"lastDay"_s)->setProperty("day", today.addDays(-1).toString(Qt::ISODate));
        click(named(u"expires"_s));
        QTRY_VERIFY(!named(u"lastDay"_s)->isVisible());
        QVERIFY(button(u"Create link"_s)->isEnabled());
    }

    void aPasswordIsAsLongAsTheServerTakes()
    {
        askNew(lake());
        QVERIFY(!named(u"password"_s)->isVisible());
        click(named(u"protects"_s));
        QTRY_VERIFY(named(u"password"_s)->hasActiveFocus());
        QVERIFY(!button(u"Create link"_s)->isEnabled());
        for (int typed = 0; typed < 9; ++typed)
            QTest::keyClick(m_window.get(), Qt::Key_A);
        QVERIFY(!button(u"Create link"_s)->isEnabled());
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QVERIFY(!m_links->busy());
        QTest::keyClick(m_window.get(), Qt::Key_A);
        QVERIFY(button(u"Create link"_s)->isEnabled());
        // Counted in bytes, as the server does.
        named(u"password"_s)->setProperty("text", QString(512, u'ü'));
        QVERIFY(button(u"Create link"_s)->isEnabled());
        named(u"password"_s)->setProperty("text", QString(513, u'ü'));
        QVERIFY(shows(u"This password is too long."_s));
        QVERIFY(!button(u"Create link"_s)->isEnabled());
        // One that is not asked for does not matter.
        click(named(u"protects"_s));
        QTRY_VERIFY(button(u"Create link"_s)->isEnabled());
    }

    void downloadsTellNoPlaceUnlessTheUserWantsIt()
    {
        const QString warning =
            u"Visitors can download the originals. Downloaded files keep all their metadata, including where they were taken."_s;
        askNew(lake());
        QVERIFY2(shows(warning), "a server that has to be asked, or is older, gives nothing else");
        click(named(u"downloads"_s));
        QTRY_VERIFY(named(u"downloads"_s)->property("checked").toBool());
        QVERIFY(!named(u"bare"_s)->isVisible());

        QObject *dialog = linkDialog();
        QVERIFY(dialog);
        dialog->setProperty("choosesFiles", true);
        QTRY_VERIFY(named(u"bare"_s)->isVisible());
        QVERIFY(!shows(warning));
        QVERIFY(shows(u"Whoever has the link can see where you were."_s));
        QVERIFY(named(u"bare"_s)->property("checked").toBool());
        click(named(u"originals"_s));
        QTRY_VERIFY(named(u"originals"_s)->property("checked").toBool());
        QVERIFY(!named(u"bare"_s)->property("checked").toBool());
        // The last control of a dialog that has room for all of them.
        QVERIFY(named(u"originals"_s)->hasActiveFocus());
        QTRY_COMPARE(scrolled(named(u"originals"_s)), 0.0);
        click(named(u"downloads"_s));
        QTRY_VERIFY(!named(u"originals"_s)->isVisible());

        // The next link does not take on what this one was to be.
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!shows(u"Allow downloads"_s));
        click(button(u"New link…"_s));
        QTRY_VERIFY(shows(u"Allow downloads"_s));
        click(named(u"downloads"_s));
        QTRY_VERIFY(named(u"bare"_s)->isVisible());
        QVERIFY(named(u"bare"_s)->property("checked").toBool());
    }

    void aLinkThatWasNotMadeKeepsTheForm()
    {
        askNew(lake());
        QSignalSpy failed(m_links, &AlbumLinks::failed);
        named(u"label"_s)->setProperty("text", u"Grandma"_s);
        {
            const HeldWorkers held(*m_library);
            QTest::keyClick(m_window.get(), Qt::Key_Return);
            QTRY_VERIFY(m_links->busy());
            QVERIFY(!button(u"Create link"_s)->isEnabled());
        }
        QTRY_COMPARE(failed.count(), 1);
        QTRY_VERIFY(starts(PhotoLibrary::describeLive(PhotoLibrary::Problem::Other)));
        QCOMPARE(named(u"label"_s)->property("text").toString(), u"Grandma"_s);
        QVERIFY(button(u"Create link"_s)->isEnabled());
        QVERIFY(!shows(u"Link created"_s));
    }

    void aSmartAlbumAsksBeforeItShowsWhatComesLater()
    {
        askNew(lake(true));
        QSignalSpy busy(m_links, &AlbumLinks::busyChanged);
        click(button(u"Create link"_s));
        QTRY_VERIFY(shows(u"Share photos you haven’t seen yet?"_s));
        QCOMPARE(busy.count(), 0);
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!shows(u"Share photos you haven’t seen yet?"_s));
        QVERIFY(button(u"Create link"_s)->isEnabled());
        QCOMPARE(busy.count(), 0);
    }

    void theAddressIsShownOnceAndCopied()
    {
        askNew(lake());
        click(named(u"protects"_s));
        const QQuickItem *password = named(u"password"_s);
        named(u"password"_s)->setProperty("text", u"open sesame"_s);
        elea::bridge::CreatedLink created{};
        created.address = rust::String(address.toStdString());
        m_links->setCreated(created);
        QTRY_VERIFY(shows(u"Link created"_s));
        QVERIFY(shows(address));
        QTRY_VERIFY(!shows(u"Allow downloads"_s));
        QCOMPARE(password->property("text").toString(), QString());

        QTRY_VERIFY(button(u"Copy link"_s)->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QTRY_VERIFY(button(u"Copied"_s)->isVisible());
        const QMimeData *copied = QGuiApplication::clipboard()->mimeData();
        QCOMPARE(copied->text(), address);
        // Tells clipboard managers not to keep it.
        QCOMPARE(copied->data(u"x-kde-passwordManagerHint"_s), "secret"_ba);

        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_COMPARE(m_links->address(), QString());
        QVERIFY(!shows(address));
    }

    void asksForWhatWasChosen()
    {
        LinkDraft draft;
        draft.originals = true;
        // Typed before the user decided against a password.
        draft.password = u"open sesame"_s;
        const auto plain = AlbumLinks::newLink(draft, false);
        QVERIFY(!plain.expires);
        QVERIFY(plain.label.empty() && plain.password.empty());
        QVERIFY(!plain.allows_downloads && !plain.gives_originals && !plain.accepts_future_photos);
        QCOMPARE(plain.access, elea::bridge::LinkAccess::View);

        draft = {.label = u" Oma "_s,
                 .lastDay = u"2030-05-04"_s,
                 .isProtected = true,
                 .password = u"open sesame"_s,
                 .downloads = true,
                 .access = AlbumLinks::Access::ViewAndAdd};
        const auto link = AlbumLinks::newLink(draft, true);
        QVERIFY(link.expires);
        const QDateTime end = QDateTime::fromSecsSinceEpoch(link.expires_at);
        QCOMPARE(end.date(), QDate(2030, 5, 4));
        QCOMPARE(end.addSecs(1).date(), QDate(2030, 5, 5));
        QCOMPARE(toQString(link.label), u"Oma"_s);
        QCOMPARE(toQString(link.password), u"open sesame"_s);
        QVERIFY(link.allows_downloads && !link.gives_originals && link.accepts_future_photos);
        QCOMPARE(link.access, elea::bridge::LinkAccess::ViewAndAdd);
        draft.originals = true;
        QVERIFY(AlbumLinks::newLink(draft, false).gives_originals);
        // What guests do not see they cannot download.
        draft.access = AlbumLinks::Access::Add;
        const auto adding = AlbumLinks::newLink(draft, false);
        QVERIFY(!adding.allows_downloads && !adding.gives_originals);
    }

    void changesOnlyWhatTheUserChanged()
    {
        const QDate day = QDate::currentDate().addDays(9);
        auto known = link("Oma", QDate::currentDate());
        known.expires = true;
        known.expires_at = noonOf(day);
        known.has_password = true;
        known.allows_downloads = true;
        known.gives_originals = true;
        const QVariantMap saved = listed(known);
        const LinkDraft same{.label = u"Oma"_s,
                             .lastDay = day.toString(Qt::ISODate),
                             .isProtected = true,
                             .password = {},
                             .downloads = true,
                             .originals = true};
        QCOMPARE(saved.value(u"lastDay"_s).toString(), same.lastDay);
        QVERIFY2(!AlbumLinks::changeOf(saved, same), "a link may end at any hour of its last day");
        const auto changed = [&](auto touch) {
            LinkDraft draft = same;
            touch(draft);
            auto change = AlbumLinks::changeOf(saved, draft);
            return change ? *std::move(change) : elea::bridge::AlbumLinkChange{};
        };

        const auto unnamed = changed([](LinkDraft &draft) { draft.label = u"  "_s; });
        QCOMPARE(names(unnamed), u"label"_s);
        QVERIFY(unnamed.label.empty());
        const auto later = changed([&](LinkDraft &draft) { draft.lastDay = day.addDays(1).toString(Qt::ISODate); });
        QCOMPARE(names(later), u"expiry"_s);
        QVERIFY(later.expires);
        QCOMPARE(later.expires_at, day.addDays(1).endOfDay().toSecsSinceEpoch());
        const auto endless = changed([](LinkDraft &draft) { draft.lastDay.clear(); });
        QCOMPARE(names(endless), u"expiry"_s);
        QVERIFY(!endless.expires);
        const auto locked = changed([](LinkDraft &draft) { draft.password = u"open sesame"_s; });
        QCOMPARE(names(locked), u"password"_s);
        QCOMPARE(toQString(locked.password), u"open sesame"_s);
        const auto open = changed([](LinkDraft &draft) {
            draft.isProtected = false;
            draft.password = u"open sesame"_s;
        });
        QCOMPARE(names(open), u"password"_s);
        QVERIFY(open.password.empty());
        const auto bare = changed([](LinkDraft &draft) { draft.originals = false; });
        QCOMPARE(names(bare), u"originals"_s);
        QVERIFY(!bare.gives_originals);
        // Nobody sees what files a link without downloads would give.
        QCOMPARE(names(changed([](LinkDraft &draft) { draft.downloads = draft.originals = false; })), u"downloads"_s);
        const auto adding = changed([](LinkDraft &draft) { draft.access = AlbumLinks::Access::Add; });
        QCOMPARE(names(adding), u"access"_s);
        QCOMPARE(adding.access, elea::bridge::LinkAccess::Add);
        QCOMPARE(names(changed([](LinkDraft &draft) {
                     draft.label = u"Opa"_s;
                     draft.access = AlbumLinks::Access::ViewAndAdd;
                 })),
                 u"label access"_s);
    }

    void aLinkWithoutAnythingGetsIt()
    {
        const QVariantMap saved = listed(link("", QDate::currentDate()));
        LinkDraft draft;
        QVERIFY(!AlbumLinks::changeOf(saved, draft));
        draft.lastDay = u"2030-05-04"_s;
        draft.isProtected = true;
        draft.password = u"open sesame"_s;
        draft.downloads = true;
        const auto change = AlbumLinks::changeOf(saved, draft);
        QVERIFY(change);
        QCOMPARE(names(*change), u"expiry password downloads"_s);
        QVERIFY(change->expires && change->allows_downloads);
        // Downloads are not allowed unseen for a link that shows nothing now and may later.
        LinkDraft adding;
        adding.downloads = true;
        adding.access = AlbumLinks::Access::Add;
        const auto letterbox = AlbumLinks::changeOf(saved, adding);
        QVERIFY(letterbox);
        QCOMPARE(names(*letterbox), u"access"_s);
    }

    void theLastDayEndsWithTheClocksChanged_data()
    {
        QTest::addColumn<QByteArray>("zone");
        QTest::addColumn<QString>("day");
        QTest::addColumn<QString>("end");
        QTest::newRow("an hour short") << "Europe/Berlin"_ba << u"2030-03-31"_s << u"2030-03-31T21:59:59Z"_s;
        QTest::newRow("the day before") << "Europe/Berlin"_ba << u"2030-03-30"_s << u"2030-03-30T22:59:59Z"_s;
        QTest::newRow("an hour more") << "Europe/Berlin"_ba << u"2030-10-27"_s << u"2030-10-27T22:59:59Z"_s;
        QTest::newRow("far ahead") << "Pacific/Kiritimati"_ba << u"2030-12-31"_s << u"2030-12-31T09:59:59Z"_s;
    }

    void theLastDayEndsWithTheClocksChanged()
    {
        QFETCH(const QByteArray, zone);
        QFETCH(const QString, day);
        QFETCH(const QString, end);
        const QByteArray before = qgetenv("TZ");
        const bool had = qEnvironmentVariableIsSet("TZ");
        const auto restore = qScopeGuard([&] {
            had ? qputenv("TZ", before) : qunsetenv("TZ");
            tzset();
        });
        qputenv("TZ", zone);
        tzset();

        LinkDraft draft;
        draft.lastDay = day;
        const qint64 seconds = AlbumLinks::newLink(draft, false).expires_at;
        QCOMPARE(QDateTime::fromSecsSinceEpoch(seconds, QTimeZone::UTC).toString(Qt::ISODate), end);
        auto known = link("", QDate(2030, 1, 1));
        known.expires = true;
        known.expires_at = seconds;
        const QVariantMap saved = listed(known);
        QCOMPARE(saved.value(u"lastDay"_s).toString(), day);
        QVERIFY(!AlbumLinks::changeOf(saved, draft));
    }

    void editingBeginsWithWhatTheLinkIs()
    {
        const QDate day = QDate::currentDate().addDays(3);
        auto known = link("Oma", QDate::currentDate());
        known.expires = true;
        known.expires_at = day.endOfDay().toSecsSinceEpoch();
        known.has_password = true;
        known.allows_downloads = true;
        known.gives_originals = true;
        known.access = elea::bridge::LinkAccess::ViewAndAdd;
        auto plain = link("", QDate::currentDate());
        show(lake(), links({known, plain}));
        linkDialog()->setProperty("choosesFiles", true);
        const QVariantMap saved = m_links->links().first().toMap();

        QTest::failOnWarning();
        edit(0);
        QTRY_VERIFY(named(u"label"_s)->hasActiveFocus());
        QCOMPARE(named(u"label"_s)->property("text").toString(), u"Oma"_s);
        QCOMPARE(named(u"lastDay"_s)->property("day").toString(), day.toString(Qt::ISODate));
        QVERIFY(checked(u"expires"_s) && checked(u"protects"_s) && checked(u"downloads"_s));
        QVERIFY(checked(u"originals"_s) && !checked(u"bare"_s));
        QVERIFY(checked(u"showsAndAdds"_s) && !checked(u"shows"_s) && !checked(u"adds"_s));
        QVERIFY(shows(u"This link has a password. Leave this empty to keep it. A new one asks everyone for it again."_s));
        QVERIFY(named(u"password"_s)->property("text").toString().isEmpty());
        QVERIFY(!AlbumLinks::changeOf(saved, draft()));

        // Nothing changed, so nothing is asked.
        QSignalSpy busy(m_links, &AlbumLinks::busyChanged);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QTRY_VERIFY(!shows(u"Edit link"_s));
        QCOMPARE(busy.count(), 0);

        // The next one takes on nothing of it.
        edit(1);
        QCOMPARE(named(u"label"_s)->property("text").toString(), QString());
        QVERIFY(!checked(u"expires"_s) && !checked(u"protects"_s) && !checked(u"downloads"_s));
        QVERIFY(checked(u"shows"_s));
        QVERIFY(!AlbumLinks::changeOf(m_links->links().last().toMap(), draft()));
        click(named(u"expires"_s));
        QTRY_COMPARE(draft().lastDay, QDate::currentDate().addDays(30).toString(Qt::ISODate));
    }

    void whatIsWrongAlreadyKeepsNobodyFromChangingTheRest()
    {
        const QDate over = QDate::currentDate().addDays(-1);
        auto known = link(qPrintable(u"🎉"_s.repeated(100)), QDate::currentDate().addDays(-9));
        known.expires = true;
        known.expires_at = over.endOfDay().toSecsSinceEpoch();
        show(lake(), links({known}));
        edit(0);
        const QString again =
            u"The link no longer works. It works again once you choose a later day or turn this off."_s;
        QVERIFY(shows(again));
        QVERIFY2(!AlbumLinks::changeOf(m_links->links().first().toMap(), draft()), "a long name stays whole");
        QVERIFY(button(u"Save"_s)->isEnabled());

        named(u"lastDay"_s)->setProperty("day", over.addDays(-1).toString(Qt::ISODate));
        QVERIFY(shows(u"Choose today or a later day."_s));
        QVERIFY(!button(u"Save"_s)->isEnabled());
        named(u"lastDay"_s)->setProperty("day", over.addDays(1).toString(Qt::ISODate));
        QVERIFY(button(u"Save"_s)->isEnabled());
        QVERIFY(!shows(again));
    }

    void aNewPasswordIsAsLongAsTheServerTakes()
    {
        auto known = link("Oma", QDate::currentDate());
        known.has_password = true;
        show(lake(), links({known}));
        edit(0);
        QVERIFY(button(u"Save"_s)->isEnabled());
        named(u"password"_s)->setProperty("text", u"short"_s);
        QVERIFY(!button(u"Save"_s)->isEnabled());
        named(u"password"_s)->setProperty("text", u"open sesame"_s);
        QVERIFY(button(u"Save"_s)->isEnabled());
        QCOMPARE(names(*AlbumLinks::changeOf(m_links->links().first().toMap(), draft())), u"password"_s);
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!shows(u"Edit link"_s));
        edit(0);
        QVERIFY(draft().password.isEmpty());
    }

    void anOlderServerHearsNothingOfOriginals()
    {
        auto known = link("Oma", QDate::currentDate());
        known.gives_originals = true;
        show(lake(), links({known}));
        edit(0);
        click(named(u"downloads"_s));
        QTRY_VERIFY(checked(u"downloads"_s));
        QVERIFY(!named(u"originals"_s)->isVisible());
        QCOMPARE(names(*AlbumLinks::changeOf(m_links->links().first().toMap(), draft())), u"downloads"_s);
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!shows(u"Edit link"_s));
        click(button(u"New link…"_s));
        QTRY_VERIFY(shows(u"Allow downloads"_s));
        click(named(u"downloads"_s));
        QTRY_VERIFY(checked(u"downloads"_s));
        QVERIFY(!AlbumLinks::newLink(draft(), false).gives_originals);
    }

    void guestsAddWhereTheServerLetsThem()
    {
        askNew(lake());
        QVERIFY(checked(u"shows"_s));
        QVERIFY(!shows(refused));
        click(named(u"adds"_s));
        QTRY_COMPARE(draft().access, AlbumLinks::Access::Add);
        QVERIFY2(!shows(u"Allow downloads"_s), "what guests do not see they cannot download");
        QTest::keyClick(m_window.get(), Qt::Key_Backtab, Qt::ShiftModifier);
        QTRY_VERIFY(named(u"showsAndAdds"_s)->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QTRY_COMPARE(draft().access, AlbumLinks::Access::ViewAndAdd);
        QVERIFY(shows(u"Allow downloads"_s));
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!shows(u"Whoever has the link can"_s));

        auto known = link("Party", QDate::currentDate());
        known.access = elea::bridge::LinkAccess::Add;
        auto disabled = links({known});
        disabled.refuses_guests = true;
        m_links->setLinks(disabled);
        edit(0);
        QVERIFY(shows(refused));
        QVERIFY(!named(u"showsAndAdds"_s)->isEnabled());
        QVERIFY2(named(u"adds"_s)->isEnabled(), "a link keeps what it has");
        click(named(u"shows"_s));
        QTRY_COMPARE(draft().access, AlbumLinks::Access::View);
        click(named(u"adds"_s));
        QTRY_COMPARE(draft().access, AlbumLinks::Access::Add);
    }

    void nobodyAddsToAnAlbumThatFillsItself()
    {
        show(lake(true), links({link("Oma", QDate::currentDate())}));
        edit(0);
        QVERIFY(!shows(u"Whoever has the link can"_s));
        named(u"label"_s)->setProperty("text", u"Opa"_s);
        QSignalSpy failed(m_links, &AlbumLinks::failed);
        // Whoever has the link sees the photos to come already.
        click(button(u"Save"_s));
        QTRY_COMPARE(failed.count(), 1);
        QVERIFY(!shows(u"Share photos you haven’t seen yet?"_s));
    }

    void aLinkThatWasNotChangedKeepsTheForm()
    {
        auto known = link("Oma", QDate::currentDate());
        show(lake(), links({known}));
        edit(0);
        QSignalSpy failed(m_links, &AlbumLinks::failed);
        QSignalSpy saved(m_links, &AlbumLinks::saved);
        named(u"label"_s)->setProperty("text", u"Opa"_s);
        click(named(u"protects"_s));
        named(u"password"_s)->setProperty("text", u"open sesame"_s);
        // The reason is below the fold of a low window.
        m_window->resize(1000, 500);
        const auto fails = [&](PhotoLibrary::Problem problem, const elea::bridge::AlbumLinksResult &now) {
            m_links->setLinks(now);
            emit m_links->failed(problem, {});
            const QString reason = PhotoLibrary::describeLive(problem);
            return QTest::qWaitFor([&] { return shows(reason) && isInView(reason); });
        };
        {
            const HeldWorkers held(*m_library);
            click(button(u"Save"_s));
            QTRY_VERIFY(m_links->busy());
            QVERIFY(!button(u"Save"_s)->isEnabled());
            QTest::keyClick(m_window.get(), Qt::Key_Escape);
            QVERIFY(shows(u"Edit link"_s));
        }
        QTRY_COMPARE(failed.count(), 1);
        QCOMPARE(saved.count(), 0);

        elea::bridge::AlbumLinksResult offline{};
        offline.error = elea::bridge::ErrorKind::Offline;
        QVERIFY(fails(PhotoLibrary::Problem::Offline, offline));
        QCOMPARE(draft().label, u"Opa"_s);
        QCOMPARE(draft().password, u"open sesame"_s);
        // What somebody else changed meanwhile is not taken back by what the user did not touch.
        known.allows_downloads = true;
        QVERIFY(fails(PhotoLibrary::Problem::LinkExpiryPast, links({known})));
        QCOMPARE(names(*AlbumLinks::changeOf(linkDialog()->property("link").toMap(), draft())), u"label password"_s);
        QVERIFY(fails(PhotoLibrary::Problem::LinkGone, links({})));
        QVERIFY(button(u"Save"_s)->isEnabled());

        emit m_links->saved();
        QTRY_VERIFY(!shows(u"Edit link"_s));
        QVERIFY(draft().password.isEmpty());
    }

    void forgetsWhatAnotherAlbumWas()
    {
        AlbumLinks links;
        links.setAlbum(lakeId);
        links.setLinks(::links({link("Grandma", QDate::currentDate())}));
        elea::bridge::CreatedLink created{};
        created.address = rust::String(address.toStdString());
        links.setCreated(created);
        links.setAlbum(u"garden"_s);
        QCOMPARE(links.status(), AlbumLinks::Status::None);
        QCOMPARE(links.links(), QVariantList{});
        QCOMPARE(links.address(), QString());
        QVERIFY(!links.shareable());
    }

    void ignoresAnswersThatComeTooLate()
    {
        AlbumLinks links;
        links.setProperty("library", QVariant::fromValue(m_library.get()));
        links.setAlbum(lakeId);
        QSignalSpy failed(&links, &AlbumLinks::failed);
        QSignalSpy saved(&links, &AlbumLinks::saved);
        links.load();
        LinkDraft renamed;
        renamed.label = u"Oma"_s;
        links.change({{u"id"_s, linkId}}, renamed);
        QVERIFY(links.busy());
        links.setAlbum(u"garden"_s);
        {
            AlbumLinks gone;
            gone.setProperty("library", QVariant::fromValue(m_library.get()));
            gone.setAlbum(lakeId);
            gone.load();
            gone.create({}, false);
        }
        settle();
        QCOMPARE(links.status(), AlbumLinks::Status::None);
        QVERIFY(!links.busy());
        QCOMPARE(failed.count() + saved.count(), 0);
    }

private:
    // Until what was asked is answered, which here is a refusal.
    void settle()
    {
        QVERIFY(m_library->workers().waitForDone(10'000));
        QCoreApplication::processEvents();
    }

    void show(const QVariantMap &album, const elea::bridge::AlbumLinksResult &links)
    {
        QMetaObject::invokeMethod(m_root.get(), "ask", Q_ARG(QVariant, album));
        settle();
        m_links->setLinks(links);
        QTRY_VERIFY(shows(u"Links to “Lake”"_s));
    }

    void askNew(const QVariantMap &album)
    {
        show(album, links({}));
        QVERIFY2(button(u"New link…"_s)->property("tip").toString().isEmpty(), "an empty list begins with a word");
        click(button(u"New link…"_s));
        QTRY_VERIFY(shows(u"Allow downloads"_s));
    }

    void edit(int index)
    {
        QList<QQuickItem *> pencils;
        for (QQuickItem *item : below(m_window->contentItem())) {
            if (item->isVisible() && item->property("tip") == u"Edit"_s)
                pencils << item;
        }
        QVERIFY(index < pencils.size());
        click(pencils.at(index));
        QTRY_VERIFY(shows(u"Edit link"_s));
    }

    // What the form holds.
    LinkDraft draft() const
    {
        LinkDraft draft;
        if (!QMetaObject::invokeMethod(linkDialog(), "draft", Q_RETURN_ARG(LinkDraft, draft)))
            qFatal("The form tells nothing");
        return draft;
    }

    bool checked(const QString &name) const { return named(name)->property("checked").toBool(); }

    // A link as the list has it.
    static QVariantMap listed(const elea::bridge::AlbumLink &link)
    {
        AlbumLinks list;
        list.setLinks(links({link}));
        return list.links().first().toMap();
    }

    // What a change is about.
    static QString names(const elea::bridge::AlbumLinkChange &change)
    {
        QStringList names;
        if (change.changes_label)
            names << u"label"_s;
        if (change.changes_expiry)
            names << u"expiry"_s;
        if (change.changes_password)
            names << u"password"_s;
        if (change.changes_downloads)
            names << u"downloads"_s;
        if (change.changes_originals)
            names << u"originals"_s;
        if (change.changes_access)
            names << u"access"_s;
        return names.join(u' ');
    }

    // Nobody is signed in, so the test has to say what the server can do.
    QObject *linkDialog() const
    {
        const auto children = m_root->property("dialog").value<QObject *>()->findChildren<QObject *>();
        const auto dialog =
            std::ranges::find_if(children, [](const QObject *child) { return child->property("choosesFiles").isValid(); });
        return dialog == children.end() ? nullptr : *dialog;
    }

    static QList<QQuickItem *> below(QQuickItem *root)
    {
        QList<QQuickItem *> found;
        for (QQuickItem *child : root->childItems())
            found << child << below(child);
        return found;
    }

    template <typename Fits>
    bool showsText(Fits fits) const
    {
        return std::ranges::any_of(below(m_window->contentItem()), [&fits](const QQuickItem *item) {
            return item->inherits("QQuickText") && item->isVisible() && fits(item->property("text").toString());
        });
    }

    bool shows(const QString &text) const
    {
        return showsText([&text](const QString &shown) { return shown == text; });
    }

    // How far down the view around an item is.
    static qreal scrolled(const QQuickItem *item)
    {
        while (item && !item->inherits("QQuickFlickable"))
            item = item->parentItem();
        return item ? item->property("contentY").toReal() : -1;
    }

    // Whether the view around a text shows all of it.
    bool isInView(const QString &text) const
    {
        const QList<QQuickItem *> items = below(m_window->contentItem());
        const auto label = std::ranges::find_if(items, [&text](const QQuickItem *item) {
            return item->inherits("QQuickText") && item->isVisible() && item->property("text") == text;
        });
        if (label == items.end())
            return false;
        const QQuickItem *view = *label;
        while (view && !view->inherits("QQuickFlickable"))
            view = view->parentItem();
        const qreal top = (*label)->mapToItem(view, QPointF()).y();
        return view && top >= 0 && top + (*label)->height() <= view->height();
    }

    bool hasScrollBar() const
    {
        return std::ranges::any_of(below(m_window->contentItem()), [](const QQuickItem *item) {
            return item->inherits("QQuickScrollBar") && item->isVisible() && item->property("orientation") == Qt::Vertical;
        });
    }

    // For a message that goes on with details.
    bool starts(const QString &text) const
    {
        return showsText([&text](const QString &shown) { return shown.startsWith(text); });
    }

    // One that shows, if there are several.
    QQuickItem *find(std::initializer_list<const char *> properties, const QString &value) const
    {
        QQuickItem *hidden = nullptr;
        for (QQuickItem *item : below(m_window->contentItem())) {
            if (!item->inherits("QQuickControl") && !item->inherits("QQuickTextField"))
                continue;
            if (std::ranges::none_of(properties, [&](const char *property) { return item->property(property) == value; }))
                continue;
            if (item->isVisible())
                return item;
            hidden = item;
        }
        if (!hidden)
            qFatal("Nothing called %s", qPrintable(value));
        return hidden;
    }

    QQuickItem *button(const QString &text) const { return find({"text", "tip"}, text); }
    QQuickItem *named(const QString &name) const { return find({"objectName"}, name); }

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
    AlbumLinks *m_links = nullptr;
};

QTEST_MAIN(TestAlbumLinks)
#include "tst_albumlinks.moc"
