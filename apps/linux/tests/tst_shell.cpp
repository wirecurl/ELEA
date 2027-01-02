#include "assets.h"
#include "contentsearch.h"
#include "photolibrary.h"
#include "photoquery.h"
#include "selection.h"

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

class TestShell : public QObject
{
    Q_OBJECT

private slots:
    void theExportNoticeStaysAboveTheDock()
    {
        // The library the views reach as a singleton; nobody is signed in to it.
        const QTemporaryDir directory;
        QVERIFY(directory.isValid());
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(&library);
        QQmlEngine engine;
        QQuickWindow window;
        window.resize(1200, 800);
        QQmlComponent component(&engine);
        component.setData("import Elea\nShell { width: 1200; height: 800 }", {});
        const std::unique_ptr<QQuickItem> shell(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(shell, qPrintable(component.errorString()));
        shell->setParentItem(window.contentItem());
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));

        const auto *notice = shell->findChild<QQuickItem *>(u"exportNotice"_s);
        QVERIFY(notice);
        const qreal bottom = notice->mapToItem(shell.get(), QPointF(0, notice->height())).y();
        for (const QString &name : {u"dock"_s, u"actionBar"_s}) {
            const auto *bar = shell->findChild<QQuickItem *>(name);
            QVERIFY2(bar, qPrintable(name));
            QCOMPARE_LT(bottom, bar->mapToItem(shell.get(), QPointF()).y());
        }
    }

    void theOpenPhotoSaysWhenItWasTakenOnceThatChanges()
    {
        const QTemporaryDir directory;
        QVERIFY(directory.isValid());
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(&library);
        QQmlEngine engine;
        QQuickWindow window;
        QQmlComponent component(&engine);
        component.setData("import Elea\nShell { width: 1200; height: 800 }", {});
        const std::unique_ptr<QQuickItem> shell(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(shell, qPrintable(component.errorString()));
        shell->setParentItem(window.contentItem());

        auto *page = shell->property("page").value<QQuickItem *>();
        auto *viewer = shell->findChild<QQuickItem *>(u"viewer"_s);
        QVERIFY(page && viewer);
        auto *assets = page->findChild<Assets *>();
        QVERIFY(assets);
        const auto takenAt = [assets](qint64 local) {
            rust::Vec<elea::bridge::AssetRow> rows;
            rows.push_back({1, local, local, 1.5F, 0x808080, 0, 0, 0, 0});
            assets->setRows(rows);
        };
        const auto shown = [page](const QString &text) {
            const auto labels = page->findChildren<QQuickItem *>();
            return std::ranges::count_if(labels, [&text](const QQuickItem *item) { return item->property("text") == text; });
        };
        takenAt(1'714'572'300);
        QVERIFY(QMetaObject::invokeMethod(viewer, "show", QVariant(0)));
        page->setProperty("infoShown", true);
        const QString before = assets->longDateText(0);
        QTRY_COMPARE(shown(before), 2);

        takenAt(1'683'036'300);
        QVERIFY(assets->longDateText(0) != before);
        QCOMPARE(shown(before), 0);
        QCOMPARE(shown(assets->longDateText(0)), 2);
    }

    void everythingFitsIntoANarrowWindow_data()
    {
        QTest::addColumn<int>("width");
        QTest::addColumn<QString>("title");
        const QString album = u"Sommerurlaub an der Mecklenburgischen Seenplatte"_s;
        for (const int width : {720, 900, 1440}) {
            QTest::addRow("photos at %d", width) << width << QString();
            QTest::addRow("album at %d", width) << width << album;
        }
    }

    void everythingFitsIntoANarrowWindow()
    {
        QFETCH(const int, width);
        QFETCH(const QString, title);
        const QTemporaryDir directory;
        QVERIFY(directory.isValid());
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(&library);
        QQmlEngine engine;
        QQuickWindow window;
        window.resize(width, 700);
        QQmlComponent component(&engine);
        component.setData("import Elea\nShell { height: 700 }", {});
        const std::unique_ptr<QQuickItem> shell(
            qobject_cast<QQuickItem *>(component.createWithInitialProperties({{u"width"_s, width}})));
        QVERIFY2(shell, qPrintable(component.errorString()));
        shell->setParentItem(window.contentItem());
        window.show();
        if (!title.isEmpty())
            QVERIFY(QMetaObject::invokeMethod(shell.get(), "open", QVariant(int(Assets::Scope::Library)), QVariant(u"1"_s), QVariant(title)));

        auto *page = shell->property("page").value<QQuickItem *>();
        QVERIFY(page);
        rust::Vec<elea::bridge::AssetRow> rows;
        rows.push_back({7, 1'714'572'300, 1'714'572'300, 1.5F, 0x808080, 0, 0, 0, 0});
        page->findChild<Assets *>()->setRows(rows);
        const auto item = [page](const QString &name) { return page->findChild<QQuickItem *>(name); };
        // The button for the libraries shows only with a shared one.
        item(u"libraryFilterButton"_s)->setVisible(true);
        const auto apart = [&](const QStringList &names) {
            qreal end = 0;
            for (const QString &name : names) {
                const QQuickItem *next = item(name);
                if (!next->isVisible())
                    continue;
                const qreal start = next->mapToItem(page, QPointF()).x();
                if (next->width() < 24 || start < end + 4)
                    return false;
                end = start + next->width();
            }
            return end <= width;
        };
        QTRY_VERIFY(item(u"selectRow"_s)->isVisible());
        QCOMPARE(item(u"periodChoice"_s)->isVisible(), title.isEmpty());
        QTRY_VERIFY(apart({u"pageTitle"_s, u"periodChoice"_s, u"libraryFilterButton"_s, u"selectRow"_s}));
        const auto *dock = shell->findChild<QQuickItem *>(u"dock"_s);
        QTRY_VERIFY(dock->property("zoomReach").toReal() > 0);
        QTRY_COMPARE_LE(dock->x() + dock->width(), width);
        // Between the two it depends on the buttons beside it.
        if (width != 900)
            QCOMPARE(item(u"libraryFilterButton"_s)->property("compact").toBool(), width == 720);

        QVERIFY(QMetaObject::invokeMethod(item(u"viewer"_s), "show", QVariant(0)));
        QTRY_VERIFY(item(u"viewerTools"_s)->isVisible());
        // All there are, as for a photo with faces that may be edited.
        for (QQuickItem *tool : item(u"viewerTools"_s)->childItems())
            tool->setVisible(true);
        item(u"viewerTools"_s)->ensurePolished();
        if (!title.isEmpty())
            QTRY_COMPARE(item(u"viewerBack"_s)->property("compact").toBool(), width < 1440);
        QTRY_VERIFY(apart({u"viewerBack"_s, u"viewerDates"_s, u"viewerTools"_s}));
    }

    void aSearchThatFindsNothingOffersToClearItsFilters_data()
    {
        QTest::addColumn<QString>("text");
        QTest::addColumn<bool>("filtered");
        QTest::newRow("a text and a filter") << u"beach"_s << true;
        QTest::newRow("a filter") << QString() << true;
        QTest::newRow("a text") << u"beach"_s << false;
    }

    void aSearchThatFindsNothingOffersToClearItsFilters()
    {
        QFETCH(const QString, text);
        QFETCH(const bool, filtered);
        const QTemporaryDir directory;
        QVERIFY(directory.isValid());
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(&library);
        QQmlEngine engine;
        QQuickWindow window;
        QQmlComponent component(&engine);
        component.setData("import Elea\nShell { width: 1200; height: 800 }", {});
        const std::unique_ptr<QQuickItem> shell(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(shell, qPrintable(component.errorString()));
        shell->setParentItem(window.contentItem());
        window.show();

        const auto current = [&shell] { return shell->property("page").value<QQuickItem *>(); };
        int searchSection = 0;
        for (const QVariant &destination : shell->property("destinations").toList()) {
            if (destination.toMap().value(u"icon"_s) == u"search"_s)
                break;
            ++searchSection;
        }
        QVERIFY(QMetaObject::invokeMethod(shell.get(), "show", QVariant(searchSection)));
        QQuickItem *searchPage = current();
        auto *query = searchPage->findChild<PhotoQuery *>();
        QVERIFY(query);
        // Otherwise the page takes its text from the field.
        QVERIFY(query->setProperty("text", text));
        // Signed out, no server says that it knows them.
        query->setProperty("takesLabels", true);
        query->setStars(filtered ? 3 : 0);
        QVERIFY(QMetaObject::invokeMethod(searchPage, "searchPhotos"));

        QQuickItem *results = current();
        QVERIFY(results != searchPage);
        auto *search = results->findChild<ContentSearch *>();
        QVERIFY(search);
        QCOMPARE(search->query(), query->id());
        auto *clear = results->findChild<QQuickItem *>(u"clearFilters"_s);
        QVERIFY(clear);
        search->setResult({elea::bridge::ErrorKind::Offline, {}, {}, elea::bridge::PictureSearch::Searched});
        QVERIFY2(!clear->isVisible(), "the filters are not why");
        search->setResult({elea::bridge::ErrorKind::None, {}, {}, elea::bridge::PictureSearch::Searched});
        QCOMPARE(clear->isVisible(), filtered);
        if (!filtered)
            return;

        QVERIFY(QMetaObject::invokeMethod(clear, "clicked"));
        QCOMPARE(query->filters(), QStringList());
        if (text.isEmpty()) {
            QCOMPARE(current(), searchPage);
            return;
        }
        QCOMPARE(current(), results);
        QCOMPARE(search->query(), text);
        QCOMPARE(results->property("title").toString(), u"“beach”"_s);
        search->setResult({elea::bridge::ErrorKind::None, {}, {}, elea::bridge::PictureSearch::Searched});
        QVERIFY(!clear->isVisible());
    }

    void photosLeftOutOfAChangeAreToldBesideItsUndo()
    {
        const QTemporaryDir directory;
        QVERIFY(directory.isValid());
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(&library);
        QQmlEngine engine;
        QQmlComponent component(&engine);
        component.setData("import Elea\nShell { width: 1200; height: 800 }", {});
        const std::unique_ptr<QQuickItem> shell(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(shell, qPrintable(component.errorString()));
        const auto *message = shell->findChild<QQuickItem *>(u"message"_s);
        QVERIFY(message);

        emit library.photosLeftOut(1);
        const QString alone = message->property("text").toString();
        QVERIFY(!alone.isEmpty() && message->property("action").toString().isEmpty());

        QVERIFY(QMetaObject::invokeMethod(shell.get(), "tellEdited", QVariant(u"Turned."_s), QVariant(u"[]"_s)));
        const QString undo = message->property("action").toString();
        emit library.photosLeftOut(1);
        QCOMPARE(message->property("text").toString(), u"Turned."_s);
        QCOMPARE(message->property("details").toString(), alone);
        QVERIFY(!undo.isEmpty());
        QCOMPARE(message->property("action").toString(), undo);
    }

    void aPhotoOthersShowCanOnlyBeLookedAt()
    {
        const QTemporaryDir directory;
        QVERIFY(directory.isValid());
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(&library);
        QQmlEngine engine;
        QQuickWindow window;
        window.resize(1200, 800);
        QQmlComponent component(&engine);
        component.setData("import Elea\nShell { width: 1200; height: 800 }", {});
        const std::unique_ptr<QQuickItem> shell(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(shell, qPrintable(component.errorString()));
        shell->setParentItem(window.contentItem());
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));

        auto *page = shell->property("page").value<QQuickItem *>();
        auto *viewer = shell->findChild<QQuickItem *>(u"viewer"_s);
        QVERIFY(page && viewer);
        page->setProperty("scope", QVariant::fromValue(Assets::Scope::Album));
        rust::Vec<elea::bridge::AssetRow> rows;
        rows.push_back({7, 1'714'572'300, 1'714'572'300, 1.5F, 0x808080, 1 << 8 | 1 << 9, 0, 0, 0});
        rows.push_back({(qint64(1) << 52) + 1, 1'714'572'300, 1'714'572'300, 1.5F, 0x808080, 1 << 7, 0, 0, 0});
        rows.push_back({(qint64(1) << 52) + 2, 1'714'572'300, 1'714'572'300, 1.5F, 0x808080, 1 << 7 | 1 << 9, 0, 0, 0});
        page->findChild<Assets *>()->setRows(rows);

        const auto offers = [page](const QString &name) {
            const auto *button = page->findChild<QQuickItem *>(name);
            if (!button)
                qFatal("No button %s", qPrintable(name));
            return button->isVisible() && button->isEnabled();
        };
        // What is behind the button of a menu shows once that is open.
        const auto offersIn = [page, &offers](const QString &button, const QString &menu, const QString &name) {
            QMetaObject::invokeMethod(page->findChild<QQuickItem *>(button), "click");
            auto *popup = page->findChild<QObject *>(menu);
            if (!popup || !QTest::qWaitFor([popup] { return popup->property("opened").toBool(); }))
                qFatal("%s does not open %s", qPrintable(button), qPrintable(menu));
            const bool offered = offers(name);
            QMetaObject::invokeMethod(popup, "close");
            if (!QTest::qWaitFor([popup] { return !popup->property("visible").toBool(); }))
                qFatal("%s stays open", qPrintable(menu));
            return offered;
        };
        const auto exports = [&offersIn] { return offersIn(u"viewerMoreButton"_s, u"viewerMenu"_s, u"exportItem"_s); };
        QVERIFY(QMetaObject::invokeMethod(viewer, "show", QVariant(0)));
        for (const QString &name : {u"favoriteButton"_s, u"trashButton"_s})
            QTRY_VERIFY2(offers(name), qPrintable(name));
        QVERIFY(exports());
        QVERIFY(QMetaObject::invokeMethod(viewer, "step", QVariant(1)));
        for (const QString &name : {u"favoriteButton"_s, u"trashButton"_s})
            QVERIFY2(!offers(name), qPrintable(name));
        QVERIFY(!exports());
        QTest::keyClick(&window, Qt::Key_E, Qt::ControlModifier | Qt::ShiftModifier);
        const QString why = PhotoLibrary::describe(PhotoLibrary::Problem::DownloadsForbidden);
        QTRY_VERIFY(std::ranges::any_of(shell->findChildren<QQuickItem *>(), [&why](const QQuickItem *item) {
            return item->isVisible() && item->property("text") == why;
        }));
        QVERIFY(QMetaObject::invokeMethod(viewer, "step", QVariant(1)));
        QVERIFY(exports());
        QVERIFY(!offers(u"favoriteButton"_s) && !offers(u"trashButton"_s));

        // As much as all of the picked ones allow.
        QVERIFY(QMetaObject::invokeMethod(viewer, "close"));
        QTRY_VERIFY(!viewer->isVisible());
        auto *picked = page->findChild<Selection *>();
        QVERIFY(picked);
        picked->toggle(0);
        QTRY_VERIFY(offers(u"removeFromAlbumAction"_s));
        picked->toggle(1);
        QVERIFY(!offers(u"removeFromAlbumAction"_s));
        // But for edits, which leave out what is not the user's.
        const auto *rest = page->findChild<QObject *>(u"photoMenu"_s);
        QVERIFY(rest);
        QVERIFY(offersIn(u"moreAction"_s, u"photoMenu"_s, u"slideshowItem"_s));
        QVERIFY(rest->property("partlyOwned").toBool() && !rest->property("owned").toBool());
        picked->toggle(0);
        QVERIFY(offersIn(u"moreAction"_s, u"photoMenu"_s, u"slideshowItem"_s));
        QVERIFY(!rest->property("partlyOwned").toBool());
        picked->toggle(0);
        QVERIFY(!page->property("ownsTarget").toBool());
    }

    void theMenuOfTheBarHoldsWhatTheBarDoesNot()
    {
        const QTemporaryDir directory;
        QVERIFY(directory.isValid());
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(&library);
        QQmlEngine engine;
        QQuickWindow window;
        window.resize(1200, 800);
        QQmlComponent component(&engine);
        component.setData("import Elea\nShell { width: 1200; height: 800 }", {});
        const std::unique_ptr<QQuickItem> shell(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(shell, qPrintable(component.errorString()));
        shell->setParentItem(window.contentItem());
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));

        auto *page = shell->property("page").value<QQuickItem *>();
        QVERIFY(page);
        rust::Vec<elea::bridge::AssetRow> rows;
        rows.push_back({7, 1'714'572'300, 1'714'572'300, 1.5F, 0x808080, 0, 0, 0, 0});
        page->findChild<Assets *>()->setRows(rows);
        auto *select = page->findChild<QQuickItem *>(u"selectButton"_s);
        auto *done = page->findChild<QQuickItem *>(u"doneButton"_s);
        auto *menu = page->findChild<QObject *>(u"photoMenu"_s);
        QVERIFY(select && done && menu);
        QTRY_VERIFY(select->isVisible());
        QVERIFY(!done->isVisible());
        QMetaObject::invokeMethod(select, "click");
        auto *picked = page->findChild<Selection *>();
        QVERIFY(picked && picked->property("active").toBool());
        QVERIFY(!select->isVisible() && done->isVisible());

        auto *more = page->findChild<QQuickItem *>(u"moreAction"_s);
        QVERIFY2(!more->isEnabled(), "nothing is picked yet");
        picked->toggle(0);
        const auto shown = [menu] {
            QStringList found;
            for (int index = 0; index < menu->property("count").toInt(); ++index) {
                QQuickItem *item = nullptr;
                QMetaObject::invokeMethod(menu, "itemAt", qReturnArg(item), index);
                if (item && item->isVisible() && item->property("text").isValid())
                    found.append(item->property("text").toString());
            }
            return found;
        };
        QMetaObject::invokeMethod(more, "click");
        QTRY_VERIFY(menu->property("opened").toBool());
        QVERIFY2(shown().contains(u"Archive"_s), qPrintable(shown().join(u'|')));
        for (const QString &there : {u"Favorite"_s, u"Add to Album"_s, u"Delete…"_s})
            QVERIFY2(!shown().contains(there), qPrintable(there));
        QMetaObject::invokeMethod(menu, "close");
        QTRY_VERIFY(!menu->property("visible").toBool());

        QMetaObject::invokeMethod(menu, "show", Q_ARG(int, 0), Q_ARG(QPointF, QPointF(100, 100)));
        QTRY_VERIFY(menu->property("opened").toBool());
        for (const QString &there : {u"Favorite"_s, u"Archive"_s, u"Add to Album"_s, u"Delete…"_s})
            QVERIFY2(shown().contains(there), qPrintable(there + u" is not among "_s + shown().join(u'|')));
    }

    void tellsWhatCameIntoAnAlbumOrWent()
    {
        const QTemporaryDir directory;
        QVERIFY(directory.isValid());
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(&library);
        QSignalSpy failed(&library, &PhotoLibrary::changeFailed);
        QQmlEngine engine;
        QQuickWindow window;
        QQmlComponent component(&engine);
        component.setData("import Elea\nShell { width: 1200; height: 800 }", {});
        const std::unique_ptr<QQuickItem> shell(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(shell, qPrintable(component.errorString()));
        shell->setParentItem(window.contentItem());

        const auto shows = [&shell](const QString &text) -> QQuickItem * {
            const auto items = shell->findChildren<QQuickItem *>();
            const auto found = std::ranges::find_if(
                items, [&text](const QQuickItem *item) { return item->isVisible() && item->property("text") == text; });
            return found != items.end() ? *found : nullptr;
        };
        emit library.filed(u"Lake"_s, true, 2, u"back"_s);
        QTRY_VERIFY(shows(u"Added to Lake."_s) && shows(u"Undo"_s));
        QVERIFY(QMetaObject::invokeMethod(shows(u"Undo"_s), "click"));
        // Nobody is signed in who could take it back.
        QCOMPARE(failed.count(), 1);

        emit library.filed(u"Lake"_s, true, 0, {});
        QTRY_VERIFY(shows(u"Already in Lake."_s));
        QVERIFY(!shows(u"Undo"_s));
        emit library.filed(u"Lake"_s, false, 3, u"back"_s);
        QTRY_VERIFY(shows(u"3 item(s) removed from the album."_s) && shows(u"Undo"_s));
    }

    void saysThatAnEditWasNotTakenUntilSomebodyIsThere()
    {
        const QTemporaryDir directory;
        QVERIFY(directory.isValid());
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(&library);
        QQmlEngine engine;
        QQuickWindow window;
        QQmlComponent component(&engine);
        component.setData("import Elea\nShell { width: 1200; height: 800 }", {});
        const std::unique_ptr<QQuickItem> shell(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(shell, qPrintable(component.errorString()));
        shell->setParentItem(window.contentItem());
        const auto *message = shell->findChild<QQuickItem *>(u"message"_s);
        QVERIFY(message && !window.isActive());

        emit library.changeFailed(PhotoLibrary::Problem::EditOutdated, u"409"_s);
        QVERIFY(message->property("waiting").toBool() && message->property("shown").toBool());
        QCOMPARE(message->property("text").toString(),
                 u"The photo was changed elsewhere in the meantime, so your edit was not saved."_s);
        QCOMPARE(message->property("details").toString(), QString());
        window.show();
        window.requestActivate();
        QVERIFY(QTest::qWaitForWindowActive(&window));
        QTRY_VERIFY(!message->property("waiting").toBool());
        QVERIFY(message->property("shown").toBool());
        // The next one is told at once.
        emit library.changeFailed(PhotoLibrary::Problem::NotAPhoto, {});
        QVERIFY(!message->property("waiting").toBool());
        QVERIFY(message->property("text").toString().startsWith(u"The change was not saved. "_s));
    }

    void whatBecameOfAVersionIsTold()
    {
        const QTemporaryDir directory;
        QVERIFY(directory.isValid());
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(&library);
        QQmlEngine engine;
        QQmlComponent component(&engine);
        component.setData("import Elea\nShell { width: 1200; height: 800 }", {});
        const std::unique_ptr<QQuickItem> shell(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(shell, qPrintable(component.errorString()));
        const auto *message = shell->findChild<QQuickItem *>(u"message"_s);
        auto *page = shell->property("page").value<QQuickItem *>();
        QVERIFY(message && page);
        const auto text = [&] { return message->property("text").toString(); };

        QVERIFY(QMetaObject::invokeMethod(page, "versionDropped", Q_ARG(QString, u"Dropped."_s), Q_ARG(QString, u"{}"_s)));
        QCOMPARE(text(), u"Dropped."_s);
        QCOMPARE(message->property("action").toString(), u"Undo"_s);

        // The edit is there without its name, which nobody at the window has seen yet.
        emit library.savedUnnamed(PhotoLibrary::Problem::TooManyVersions);
        QCOMPARE(text(), PhotoLibrary::describeUnnamed(PhotoLibrary::Problem::TooManyVersions));
        QVERIFY(message->property("action").toString().isEmpty());
        QVERIFY(message->property("waiting").toBool() && message->property("shown").toBool());

        emit library.changeFailed(PhotoLibrary::Problem::VersionsUnsupported, u"409"_s);
        QCOMPARE(text(), PhotoLibrary::describe(PhotoLibrary::Problem::VersionsUnsupported));
        emit library.changeFailed(PhotoLibrary::Problem::LaterEdit, {});
        QCOMPARE(text(), PhotoLibrary::describeRefused(PhotoLibrary::Problem::LaterEdit));
        QVERIFY(text() != PhotoLibrary::describe(PhotoLibrary::Problem::LaterEdit));
        QVERIFY(message->property("details").toString().isEmpty());
        emit library.changeFailed(PhotoLibrary::Problem::VersionGone, {});
        QCOMPARE(text(), u"The change was not saved. "_s + PhotoLibrary::describe(PhotoLibrary::Problem::VersionGone));
    }

    void lightAndColourAreForThePhotosAmongWhatIsPicked()
    {
        const QTemporaryDir directory;
        QVERIFY(directory.isValid());
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(&library);
        QSignalSpy failed(&library, &PhotoLibrary::changeFailed);
        QQmlEngine engine;
        QQuickWindow window;
        QQmlComponent component(&engine);
        component.setData("import Elea\nShell { width: 1200; height: 800 }", {});
        const std::unique_ptr<QQuickItem> shell(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(shell, qPrintable(component.errorString()));
        shell->setParentItem(window.contentItem());

        auto *page = shell->property("page").value<QQuickItem *>();
        auto *viewer = shell->findChild<QQuickItem *>(u"viewer"_s);
        const auto *message = shell->findChild<QQuickItem *>(u"message"_s);
        QVERIFY(page && viewer && message);
        rust::Vec<elea::bridge::AssetRow> rows;
        rows.push_back({7, 1'714'572'300, 1'714'572'300, 1.5F, 0x808080, 0, 0, 0, 0});
        rows.push_back({8, 1'714'572'300, 1'714'572'300, 1.5F, 0x808080, 1 << 1, 0, 0, 0});
        rows.push_back({(qint64(1) << 52) + 1, 1'714'572'300, 1'714'572'300, 1.5F, 0x808080, 1 << 7, 0, 0, 0});
        rows.push_back({9, 1'714'572'300, 1'714'572'300, 1.5F, 0x808080, 0, 0, 0, 0});
        page->findChild<Assets *>()->setRows(rows);
        auto *picked = page->findChild<Selection *>();
        QVERIFY(picked);
        // What it says, or nothing where the library was asked, which nobody is signed in to.
        const auto does = [&](const char *action) {
            failed.clear();
            QMetaObject::invokeMethod(page, action, QVariant());
            return failed.isEmpty() ? message->property("text").toString() : QString();
        };
        const auto videos = u"Videos have no settings for light and colour."_s;
        const auto several = u"Light and colour can only be copied from a single photo."_s;

        picked->toggle(1);
        QCOMPARE(does("copyColour"), videos);
        QCOMPARE(does("pasteColour"), videos);
        picked->toggle(2);
        QCOMPARE(does("copyColour"), videos);
        picked->toggle(0);
        QVERIFY2(does("copyColour").isEmpty(), "there is one photo of the user's among them");
        QVERIFY(does("pasteColour").startsWith(u"Copy light and colour"_s));
        picked->toggle(3);
        QCOMPARE(does("copyColour"), several);

        QVERIFY(QMetaObject::invokeMethod(viewer, "show", QVariant(0)));
        QVERIFY2(does("copyColour").isEmpty(), "in the viewer it is the photo shown");
        QVERIFY(QMetaObject::invokeMethod(viewer, "step", QVariant(1)));
        QCOMPARE(does("copyColour"), videos);
    }

    void theInfoOfAPhotoOpensItsHistoryInTheEditor()
    {
        const QTemporaryDir directory;
        QVERIFY(directory.isValid());
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(&library);
        QQmlEngine engine;
        QQuickWindow window;
        QQmlComponent component(&engine);
        component.setData("import Elea\nShell { width: 1200; height: 800 }", {});
        const std::unique_ptr<QQuickItem> shell(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(shell, qPrintable(component.errorString()));
        shell->setParentItem(window.contentItem());

        auto *page = shell->property("page").value<QQuickItem *>();
        auto *viewer = shell->findChild<QQuickItem *>(u"viewer"_s);
        QVERIFY(page && viewer);
        rust::Vec<elea::bridge::AssetRow> rows;
        rows.push_back({7, 1'714'572'300, 1'714'572'300, 1.5F, 0x808080, 0, 0, 0, 0});
        page->findChild<Assets *>()->setRows(rows);
        QVERIFY(QMetaObject::invokeMethod(viewer, "show", QVariant(0)));
        auto *editor = page->findChild<QObject *>(u"photoEditor"_s);
        auto *button = page->findChild<QObject *>(u"editHistory"_s);
        QVERIFY(editor && button);
        QVERIFY(!editor->property("active").toBool());
        QVERIFY(QMetaObject::invokeMethod(button, "click"));
        QVERIFY(editor->property("active").toBool());
        auto *view = editor->property("item").value<QObject *>();
        QVERIFY(view && view->property("historyShown").toBool());
        QCOMPARE(view->property("editor").value<QObject *>()->property("key").toLongLong(), 7);
    }

    void aVideoIsTrimmedInItsOwnEditor()
    {
        const QTemporaryDir directory;
        QVERIFY(directory.isValid());
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(&library);
        QQmlEngine engine;
        QQuickWindow window;
        QQmlComponent component(&engine);
        component.setData("import Elea\nShell { width: 1200; height: 800 }", {});
        const std::unique_ptr<QQuickItem> shell(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(shell, qPrintable(component.errorString()));
        shell->setParentItem(window.contentItem());

        auto *page = shell->property("page").value<QQuickItem *>();
        auto *viewer = shell->findChild<QQuickItem *>(u"viewer"_s);
        QVERIFY(page && viewer);
        constexpr quint32 kVideo = 1 << 1;
        rust::Vec<elea::bridge::AssetRow> rows;
        rows.push_back({7, 1'714'572'300, 1'714'572'300, 1.5F, 0x808080, kVideo, 0, 0, 0});
        page->findChild<Assets *>()->setRows(rows);
        QVERIFY(QMetaObject::invokeMethod(viewer, "show", QVariant(0)));
        auto *photoEditor = page->findChild<QObject *>(u"photoEditor"_s);
        auto *trimEditor = page->findChild<QObject *>(u"trimEditor"_s);
        auto *button = page->findChild<QObject *>(u"trimButton"_s);
        auto *history = page->findChild<QObject *>(u"trimHistory"_s);
        QVERIFY(photoEditor && trimEditor && button && history);

        // No server that trims.
        QVERIFY(!page->property("canTrimViewed").toBool());
        QVERIFY(QMetaObject::invokeMethod(button, "click"));
        QVERIFY(!photoEditor->property("active").toBool());
        QVERIFY(!trimEditor->property("active").toBool());

        QVERIFY(page->setProperty("canTrim", true));
        QVERIFY(QMetaObject::invokeMethod(history, "click"));
        QVERIFY(!photoEditor->property("active").toBool());
        QVERIFY(trimEditor->property("active").toBool());
        QVERIFY(page->property("editing").toBool());
        auto *view = trimEditor->property("item").value<QObject *>();
        QVERIFY(view && view->property("historyShown").toBool());
        QCOMPARE(view->property("draft").value<QObject *>()->property("key").toLongLong(), 7);
        QVERIFY(QMetaObject::invokeMethod(view, "closed"));
        QVERIFY(!trimEditor->property("active").toBool());
    }
};

QTEST_MAIN(TestShell)
#include "tst_shell.moc"
