#include "foreigntext.h"
#include "tileserver.h"

#include <QAccessible>
#include <QDesktopServices>
#include <QDirIterator>
#include <QGeoCoordinate>
#include <QImage>
#include <QNetworkProxyFactory>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickImageProvider>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSet>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QWheelEvent>
#include <QtQml/QQmlExtensionPlugin>

#include <algorithm>
#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

namespace {

// Qt asks it for every host but this computer. Nothing gets out: no proxy listens where it points to.
class Watch : public QNetworkProxyFactory
{
public:
    explicit Watch(QStringList *elsewhere)
        : m_elsewhere(elsewhere)
    {
    }

    QList<QNetworkProxy> queryProxy(const QNetworkProxyQuery &query) override
    {
        m_elsewhere->append(query.url().toString());
        return {QNetworkProxy(QNetworkProxy::HttpProxy, u"127.0.0.1"_s, 9)};
    }

private:
    QStringList *const m_elsewhere;
};

class Blank : public QQuickImageProvider
{
public:
    Blank()
        : QQuickImageProvider(Image)
    {
    }

    QImage requestImage(const QString &, QSize *, const QSize &) override
    {
        QImage image(8, 8, QImage::Format_RGB32);
        image.fill(Qt::gray);
        return image;
    }
};

const QVariantList places{
    QVariantMap{{u"name"_s, u"Esslingen"_s}, {u"count"_s, 10}, {u"cover"_s, 1}, {u"latitude"_s, 48.74}, {u"longitude"_s, 9.31}},
    QVariantMap{{u"name"_s, u"Lisbon"_s}, {u"count"_s, 5}, {u"cover"_s, 3}, {u"latitude"_s, 38.72}, {u"longitude"_s, -9.14}}};

const QVariantList farApart{
    QVariantMap{{u"name"_s, u"San Francisco"_s}, {u"count"_s, 10}, {u"cover"_s, 1}, {u"latitude"_s, 37.77}, {u"longitude"_s, -122.42}},
    QVariantMap{{u"name"_s, u"Lisbon"_s}, {u"count"_s, 7}, {u"cover"_s, 2}, {u"latitude"_s, 38.72}, {u"longitude"_s, -9.14}},
    QVariantMap{{u"name"_s, u"Sydney"_s}, {u"count"_s, 5}, {u"cover"_s, 3}, {u"latitude"_s, -33.87}, {u"longitude"_s, 151.21}}};

// How opaque the item below root that says text is, or 0 without one.
double opacityOf(const QQuickItem *root, const QString &text)
{
    if (!root->isVisible())
        return 0;
    if (root->property("text") == text)
        return root->opacity();
    double opacity = 0;
    for (const QQuickItem *child : root->childItems())
        opacity = std::max(opacity, root->opacity() * opacityOf(child, text));
    return opacity;
}

// The pins of the places below root.
void collectPins(QQuickItem *root, QList<QQuickItem *> &pins)
{
    if (root->objectName() == u"place")
        pins.append(root);
    for (QQuickItem *child : root->childItems())
        collectPins(child, pins);
}

QString accessibleName(QQuickItem *item)
{
    const QAccessibleInterface *spoken = QAccessible::queryAccessibleInterface(item);
    return spoken != nullptr ? spoken->text(QAccessible::Name) : QString();
}

} // namespace

// The map of the places with a server of its own for the tiles.
class TestPlacesMap : public QObject
{
    Q_OBJECT

private slots:
    void initTestCase()
    {
        QVERIFY(m_cache.isValid());
        qputenv("XDG_CACHE_HOME", m_cache.path().toUtf8());
        QNetworkProxyFactory::setApplicationProxyFactory(new Watch(&m_elsewhere));
    }

    void init() { m_elsewhere.clear(); }

    void asksNobodyButTheServerOfTheTiles_data()
    {
        QTest::addColumn<bool>("kept");
        QTest::newRow("kept by the library") << true;
        QTest::newRow("kept by Qt") << false;
    }

    void asksNobodyButTheServerOfTheTiles()
    {
        QFETCH(const bool, kept);
        TileServer server;
        QSignalSpy asked(&server, &TileServer::asked);
        show(server.url(), kept);
        QTRY_VERIFY(asked.count() >= 4);
        for (const QVariantList &arguments : asked) {
            static const QRegularExpression tile(u"^/secret/tiles/\\d+/\\d+/\\d+\\.png$"_s);
            QVERIFY2(tile.match(arguments.first().toString()).hasMatch(), qPrintable(arguments.first().toString()));
        }
        QCOMPARE(m_elsewhere, QStringList());
        // Only what the library does not keep itself; there it would outlive the account.
        if (kept)
            QCOMPARE(tilesOnDisk(), 0);
        else
            QTRY_VERIFY(tilesOnDisk() > 0);
    }

    // Qt names the files after the place on the map alone, so it would take those of OpenStreetMap for the server's.
    void showsNoneOfTheTilesQtKept()
    {
        const auto pathsOf = [](const QSignalSpy &spy) {
            QSet<QString> paths;
            for (const QVariantList &arguments : spy)
                paths.insert(arguments.first().toString());
            return paths;
        };
        TileServer old;
        QSignalSpy askedOld(&old, &TileServer::asked);
        // Not where another test has been.
        show(old.url(), false, farApart);
        QTRY_VERIFY(askedOld.count() >= 4);
        QTRY_VERIFY(tilesOnDisk() >= pathsOf(askedOld).size());
        cleanup();

        TileServer server;
        QSignalSpy asked(&server, &TileServer::asked);
        show(server.url(), true, farApart);
        QTRY_VERIFY(pathsOf(asked).contains(pathsOf(askedOld)));
    }

    void takesOtherTilesWithoutMoving()
    {
        TileServer server;
        QSignalSpy asked(&server, &TileServer::asked);
        QQuickItem *map = showPin(server.url());
        map->setProperty("center", QVariant::fromValue(QGeoCoordinate(48.1, 11.5)));
        map->setProperty("zoomLevel", 6.3);
        QTRY_VERIFY(asked.count() >= 4);
        const auto center = map->property("center").value<QGeoCoordinate>();

        TileServer dense;
        QSignalSpy askedDense(&dense, &TileServer::asked);
        map->setProperty("tiles", dense.url());
        QTRY_VERIFY(askedDense.count() >= 4);
        QCOMPARE(map->property("zoomLevel").toDouble(), 6.3);
        QCOMPARE(map->property("center").value<QGeoCoordinate>(), center);
        QVERIFY(!map->property("moved").toBool());
        QCOMPARE(map->property("maximumZoomLevel").toDouble(), 19.0);
    }

    void showsPlacesOnSeveralContinents()
    {
        TileServer server;
        QSignalSpy asked(&server, &TileServer::asked);
        show(server.url(), true, farApart);
        QTRY_VERIFY(asked.count() >= 4);
        for (const QString &count : {u"10"_s, u"7"_s, u"5"_s})
            QCOMPARE(opacityOf(m_root.get(), count), 1.0);
    }

    void keepsThePinsClearOfWhatLiesOverIt_data()
    {
        QTest::addColumn<QVariantList>("shown");
        QTest::addColumn<QSize>("size");
        const auto place = [](const QString &name, double latitude, double longitude) {
            return QVariantMap{{u"name"_s, name}, {u"count"_s, 1}, {u"cover"_s, 1}, {u"latitude"_s, latitude}, {u"longitude"_s, longitude}};
        };
        const QVariantList northToSouth{place(u"Hamburg"_s, 53.55, 9.99), place(u"Ulm"_s, 48.4, 9.99), place(u"Kempten"_s, 47.73, 10.32),
                                        place(u"Tunis"_s, 36.8, 10.18)};
        const QVariantList overTheWorld{place(u"Reykjavik"_s, 64.15, -21.94), place(u"Sydney"_s, -33.87, 151.21),
                                        place(u"Lima"_s, -12.05, -77.04), place(u"Melbourne"_s, -37.81, 144.96)};
        // The least the window can be, and an ordinary one.
        for (const QSize size : {QSize(720, 520), QSize(1440, 920)}) {
            QTest::addRow("north to south, %d", size.width()) << northToSouth << size;
            QTest::addRow("over the world, %d", size.width()) << overTheWorld << size;
        }
    }

    void keepsThePinsClearOfWhatLiesOverIt()
    {
        QFETCH(const QVariantList, shown);
        QFETCH(const QSize, size);
        TileServer server;
        show(server.url(), true, shown, size, {{u"covered"_s, 86}});
        const QRectF clear(0, 86, size.width(), size.height() - 2 * 86);
        const auto pins = [this] {
            QList<QQuickItem *> found;
            collectPins(m_root.get(), found);
            return found;
        };
        const auto allClear = [&pins, &clear] {
            const QList<QQuickItem *> found = pins();
            return !found.isEmpty() && std::ranges::all_of(found, [&clear](QQuickItem *pin) {
                return clear.contains(pin->mapRectToScene(pin->boundingRect()));
            });
        };
        QTRY_VERIFY(m_root->property("fitted").toBool());
        QTRY_VERIFY(allClear());
        QVERIFY(pins().size() < shown.size());

        // A pin of several places zooms in on them.
        const QList<QQuickItem *> before = pins();
        const auto group = std::ranges::find_if(before, [](QQuickItem *pin) { return accessibleName(pin).contains(u','); });
        QVERIFY(group != before.end());
        const QStringList names = accessibleName(*group).split(u", "_s);
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, (*group)->mapToScene((*group)->boundingRect().center()).toPoint());
        const auto isClear = [&pins, &clear](const QString &name) {
            const QList<QQuickItem *> found = pins();
            const auto pin = std::ranges::find_if(found, [&name](QQuickItem *of) { return accessibleName(of).split(u", "_s).contains(name); });
            return pin != found.end() && clear.contains((*pin)->mapRectToScene((*pin)->boundingRect()));
        };
        QTRY_COMPARE_GT(pins().size(), before.size());
        for (const QString &name : names)
            QTRY_VERIFY2(isClear(name), qPrintable(name));
    }

    void putsAPinWithTheMouse()
    {
        TileServer server;
        QQuickItem *map = showPin(server.url());
        const auto pin = [map] { return map->property("pin").value<QGeoCoordinate>(); };
        const auto center = [map] { return map->property("center").value<QGeoCoordinate>(); };
        QVERIFY(!pin().isValid());
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, QPoint(300, 200));
        QVERIFY(pin().isValid());
        QVERIFY2(pin().longitude() < center().longitude() && pin().latitude() > center().latitude(), "north west of the middle");

        // It shows there with the next frame: the white dot in its middle.
        QTRY_COMPARE(m_window->grabWindow().pixelColor(300, 200), QColor(Qt::white));

        // Dragging the pin leaves the map where it is.
        const QGeoCoordinate before = center();
        const QGeoCoordinate start = pin();
        drag({300, 200}, {500, 200});
        QCOMPARE(center(), before);
        QVERIFY(pin().longitude() > center().longitude());
        QVERIFY(qAbs(pin().latitude() - start.latitude()) < 0.5);

        // Dragging the map leaves the pin where it is.
        const QGeoCoordinate dropped = pin();
        drag({200, 400}, {260, 400});
        QCOMPARE(pin(), dropped);
        QVERIFY(center().longitude() < before.longitude());
    }

    void showsThePinOnTheWholeWorld()
    {
        TileServer server;
        QQuickItem *map = showPin(server.url());
        map->setProperty("zoomLevel", map->property("minimumZoomLevel"));
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, QPoint(300, 200));
        QVERIFY(map->property("pin").value<QGeoCoordinate>().isValid());
        QTRY_COMPARE(m_window->grabWindow().pixelColor(300, 200), QColor(Qt::white));
    }

    void putsAPinWithTheKeyboard()
    {
        TileServer server;
        QQuickItem *map = showPin(server.url());
        const auto pin = [map] { return map->property("pin").value<QGeoCoordinate>(); };
        const qreal zoom = map->property("zoomLevel").toReal();
        map->forceActiveFocus(Qt::TabFocusReason);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        const QGeoCoordinate middle = pin();
        QVERIFY(middle.isValid());
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QTest::keyClick(m_window.get(), Qt::Key_Up);
        QTest::keyClick(m_window.get(), Qt::Key_Enter);
        QVERIFY(pin().longitude() > middle.longitude() && pin().latitude() > middle.latitude());
        QTest::keyClick(m_window.get(), '+');
        QTRY_VERIFY(map->property("zoomLevel").toReal() > zoom + 0.9);
        QTest::keyClick(m_window.get(), '-');
        QTRY_VERIFY(map->property("zoomLevel").toReal() < zoom + 0.1);
    }

    void saysWhoseItIsAndAllAboutItOnceAsked_data()
    {
        QTest::addColumn<bool>("onElea");
        QTest::addColumn<QString>("name");
        QTest::addColumn<QStringList>("links");
        const QString map = u"https://www.openstreetmap.org/copyright"_s;
        QTest::newRow("of an Elea server") << true << u"© OpenMapTiles © OpenStreetMap"_s
                                           << QStringList{map, u"https://openmaptiles.org/"_s, u"https://openfreemap.org/"_s,
                                                          u"https://www.geonames.org/"_s, u"https://creativecommons.org/licenses/by/4.0/"_s};
        QTest::newRow("of Immich") << false << u"© OpenStreetMap"_s << QStringList{map};
    }

    void saysWhoseItIsAndAllAboutItOnceAsked()
    {
        QFETCH(const bool, onElea);
        QFETCH(const QString, name);
        QFETCH(const QStringList, links);
        TileServer server;
        QQuickItem *map = showPin(server.url());
        map->setProperty("onElea", onElea);
        auto *credit = map->findChild<QQuickItem *>(u"credit"_s);
        QVERIFY(credit);
        QVERIFY(credit->isVisible());
        QCOMPARE(credit->property("text").toString(), name);
        QCOMPARE(accessibleName(credit), name + u", About this map"_s);
        QVERIFY(QRectF(0, 0, 800, 600).contains(credit->mapRectToScene(credit->boundingRect())));

        const QPoint button = credit->mapToScene(credit->boundingRect().center()).toPoint();
        auto *about = credit->findChild<QObject *>(u"about"_s);
        QVERIFY(about);
        QDesktopServices::setUrlHandler(u"https"_s, this, "open");
        for (qsizetype row = 0; row < links.size(); ++row) {
            QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, button);
            QTRY_VERIFY(about->property("opened").toBool());
            QQuickItem *source = nullptr;
            QMetaObject::invokeMethod(about, "itemAt", Q_RETURN_ARG(QQuickItem *, source), Q_ARG(int, int(row)));
            QVERIFY(source);
            QVERIFY2(source->width() >= source->implicitWidth(), "cut off");
            // The arrow keys reach every row that shows and no other.
            for (qsizetype press = 0; press <= row; ++press)
                QTest::keyClick(m_window.get(), Qt::Key_Down);
            QTest::keyClick(m_window.get(), Qt::Key_Return);
            QTRY_VERIFY(!about->property("visible").toBool());
        }
        QDesktopServices::unsetUrlHandler(u"https"_s);
        QCOMPARE(m_opened, links);

        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, button);
        QTRY_VERIFY(about->property("opened").toBool());
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!about->property("visible").toBool());

        // A click beside it only closes it.
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, button);
        QTRY_VERIFY(about->property("opened").toBool());
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, QPoint(200, 200));
        QTRY_VERIFY(!about->property("visible").toBool());
        QVERIFY(!map->property("pin").value<QGeoCoordinate>().isValid());
    }

    void foldsTheNameUpOnceTheUserMovesIt_data()
    {
        QTest::addColumn<QString>("how");
        for (const auto *how : {"drag", "wheel", "touchpad", "double click", "arrow key", "plus"})
            QTest::newRow(how) << QString::fromLatin1(how);
    }

    void foldsTheNameUpOnceTheUserMovesIt()
    {
        QFETCH(const QString, how);
        TileServer server;
        QQuickItem *map = showPin(server.url());
        auto *credit = map->findChild<QQuickItem *>(u"credit"_s);
        QVERIFY(credit);
        auto *name = credit->findChild<QQuickItem *>(u"name"_s);
        QVERIFY(name);
        const QString spoken = u"© OpenStreetMap, About this map"_s;
        QCOMPARE(accessibleName(credit), spoken);
        const QPointF corner = credit->mapToScene(QPointF(credit->width(), credit->height()));

        // What it does by itself, for its size or for a place found by its name, is no move of the user.
        map->setSize(QSizeF(700, 500));
        map->setSize(QSizeF(800, 600));
        QMetaObject::invokeMethod(map, "goTo", Q_ARG(QGeoCoordinate, QGeoCoordinate(48.1, 11.5)));
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, QPoint(300, 200));
        QTest::qWait(50);
        QVERIFY(!credit->property("folded").toBool());
        QVERIFY(name->width() > 50);

        const QPointF middle(400, 300);
        if (how == u"drag") {
            drag({200, 400}, {260, 400});
        } else if (how == u"wheel") {
            wheel({}, {0, 120}, Qt::NoScrollPhase);
        } else if (how == u"touchpad") {
            wheel({0, 20}, {0, 20}, Qt::ScrollUpdate);
        } else if (how == u"double click") {
            QTest::mouseDClick(m_window.get(), Qt::LeftButton, {}, middle.toPoint());
        } else {
            map->forceActiveFocus(Qt::TabFocusReason);
            if (how == u"plus")
                QTest::keyClick(m_window.get(), '+');
            else
                QTest::keyClick(m_window.get(), Qt::Key_Left);
        }
        QTRY_VERIFY(credit->property("folded").toBool());
        QTRY_COMPARE(name->width(), 0.0);
        QCOMPARE(credit->width(), credit->height());
        QCOMPARE(credit->mapToScene(QPointF(credit->width(), credit->height())), corner);
        QCOMPARE(accessibleName(credit), spoken);

        // The next time it opens, it says so again.
        map->setVisible(false);
        map->setVisible(true);
        QTRY_VERIFY(name->width() > 50);
    }

    void foldsTheNameUpAtOnceWithReducedMotion()
    {
        TileServer server;
        QQuickItem *map = showPin(server.url());
        auto *credit = map->findChild<QQuickItem *>(u"credit"_s);
        QVERIFY(credit);
        auto *name = credit->findChild<QQuickItem *>(u"name"_s);
        QVERIFY(name);
        credit->setProperty("reducedMotion", true);
        map->setProperty("moved", true);
        QCOMPARE(name->width(), 0.0);
        QCOMPARE(name->opacity(), 0.0);
    }

    void keepsTheNameWhileItFitsItselfToThePlaces()
    {
        TileServer server;
        show(server.url(), true, farApart);
        auto *credit = m_root->findChild<QQuickItem *>(u"credit"_s);
        QVERIFY(credit);
        QTRY_VERIFY(m_root->property("fitted").toBool());
        m_root->setSize(QSizeF(500, 400));
        QTest::qWait(50);
        QVERIFY(!credit->property("folded").toBool());
    }

    // Which of them is the longest depends on the language.
    void hasRoomForTheLongestOfTheCredits()
    {
        TileServer server;
        QQuickItem *map = showPin(server.url());
        map->setProperty("onElea", true);
        auto *credit = map->findChild<QQuickItem *>(u"credit"_s);
        QVERIFY(credit);
        auto *about = credit->findChild<QObject *>(u"about"_s);
        QVERIFY(about);
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, credit->mapToScene(credit->boundingRect().center()).toPoint());
        QTRY_VERIFY(about->property("opened").toBool());
        QCOMPARE(about->property("count").toInt(), 5);
        for (int row = 0; row < 5; ++row) {
            QQuickItem *source = nullptr;
            QMetaObject::invokeMethod(about, "itemAt", Q_RETURN_ARG(QQuickItem *, source), Q_ARG(int, row));
            QVERIFY(source);
            const QVariant words = source->property("text");
            source->setProperty("text", u"Bereitgestellt von jemandem mit einem langen Namen"_s);
            QVERIFY(source->implicitWidth() > 260);
            QTRY_VERIFY2(source->width() >= source->implicitWidth(), qPrintable(words.toString()));
            source->setProperty("text", words);
        }
    }

    void keepsTheCreditsOpenAndTheFocusAsTheNameFoldsUp()
    {
        TileServer server;
        QQuickItem *map = showPin(server.url());
        auto *credit = map->findChild<QQuickItem *>(u"credit"_s);
        QVERIFY(credit);
        auto *about = credit->findChild<QObject *>(u"about"_s);
        QVERIFY(about);
        credit->forceActiveFocus(Qt::TabFocusReason);
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QTRY_VERIFY(about->property("opened").toBool());
        map->setProperty("moved", true);
        QTRY_COMPARE(credit->width(), credit->height());
        QVERIFY(about->property("opened").toBool());
        // Its right edge stays at that of the button, which has become shorter.
        QTRY_COMPARE(about->property("x").toReal(), credit->width() - about->property("width").toReal());
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!about->property("visible").toBool());
        QVERIFY(credit->hasActiveFocus());
    }

    // The tiles are a map of their own, which must stay below what is put on them.
    void movesTheTilesWithTheMap()
    {
        TileServer server;
        QQuickItem *map = showPin(server.url());
        const QList<QQuickItem *> children = map->childItems();
        const auto found = std::ranges::find(children, u"ground"_s, &QQuickItem::objectName);
        QVERIFY(found != children.end());
        QQuickItem *ground = *found;
        const auto places = [](QQuickItem *of) {
            QPointF point;
            QMetaObject::invokeMethod(of, "fromCoordinate", Q_RETURN_ARG(QPointF, point),
                                      Q_ARG(QGeoCoordinate, QGeoCoordinate(48.1, 11.5)), Q_ARG(bool, false));
            return point;
        };
        // Also where the world would not fill the map, and further in than there are tiles.
        for (const double zoom : {3.0, 7.4, 30.0, 0.0}) {
            map->setProperty("zoomLevel", zoom);
            QMetaObject::invokeMethod(map, "pan", Q_ARG(int, 35), Q_ARG(int, -20));
            QCOMPARE(ground->property("zoomLevel"), map->property("zoomLevel"));
            QCOMPARE(places(ground), places(map));
        }
        const double least = map->property("zoomLevel").toDouble();
        map->setSize(QSizeF(1600, 1200));
        QVERIFY(map->property("zoomLevel").toDouble() > least);
        QCOMPARE(ground->property("zoomLevel"), map->property("zoomLevel"));
        QCOMPARE(places(ground), places(map));
    }

    void cleanup()
    {
        m_opened.clear();
        m_root.reset();
        m_window.reset();
        m_engine.reset();
    }

public slots:
    void open(const QUrl &url) { m_opened.append(url.toString()); }

private:
    void show(const QString &tiles, bool kept, const QVariantList &shown = places, QSize size = {800, 600}, const QVariantMap &more = {})
    {
        m_engine = std::make_unique<QQmlEngine>();
        // Tiles come all the same.
        guardAgainstForeignText(*m_engine);
        m_engine->addImageProvider(u"asset"_s, new Blank);
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(size);
        QQmlComponent component(m_engine.get(), "Elea", "PlacesMap");
        QVariantMap properties{{u"places"_s, shown}, {u"tiles"_s, tiles}, {u"emptyCache"_s, kept ? m_cache.filePath(u"map"_s) : QString()},
                               {u"width"_s, size.width()}, {u"height"_s, size.height()}};
        properties.insert(more);
        m_root.reset(qobject_cast<QQuickItem *>(component.createWithInitialProperties(properties)));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
    }

    // A map that keeps the pin where it is put, zoomed in enough to have north and south.
    QQuickItem *showPin(const QString &tiles)
    {
        m_engine = std::make_unique<QQmlEngine>();
        // Tiles come all the same.
        guardAgainstForeignText(*m_engine);
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(800, 600);
        QQmlComponent component(m_engine.get());
        component.setData("import Elea\nPinMap { width: 800; height: 600; zoomLevel: 4; onPlaced: at => pin = at }", {});
        m_root.reset(qobject_cast<QQuickItem *>(
            component.createWithInitialProperties({{u"tiles"_s, tiles}, {u"emptyCache"_s, m_cache.filePath(u"map"_s)}})));
        if (!m_root) {
            QTest::qFail(qPrintable(component.errorString()), __FILE__, __LINE__);
            return nullptr;
        }
        m_root->setParentItem(m_window->contentItem());
        m_window->show();
        if (!QTest::qWaitForWindowExposed(m_window.get()))
            QTest::qFail("the window does not show", __FILE__, __LINE__);
        return m_root.get();
    }

    void wheel(QPoint pixels, QPoint angle, Qt::ScrollPhase phase)
    {
        const QPointF at(400, 300);
        QWheelEvent event(at, m_window->mapToGlobal(at), pixels, angle, Qt::NoButton, Qt::NoModifier, phase, false);
        QCoreApplication::sendEvent(m_window.get(), &event);
    }

    void drag(QPoint from, QPoint to)
    {
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, from);
        for (int step = 1; step <= 10; ++step) {
            QTest::mouseMove(m_window.get(), from + (to - from) * step / 10);
            // A drag that rests before the release throws nothing.
            QTest::qWait(step < 10 ? 10 : 200);
        }
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, to);
    }

    int tilesOnDisk() const
    {
        int count = 0;
        for (QDirIterator it(m_cache.path(), {u"*.png"_s}, QDir::Files, QDirIterator::Subdirectories); it.hasNext(); it.next())
            ++count;
        return count;
    }

    QTemporaryDir m_cache;
    QStringList m_elsewhere;
    QStringList m_opened;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
};

QTEST_MAIN(TestPlacesMap)
#include "tst_placesmap.moc"
