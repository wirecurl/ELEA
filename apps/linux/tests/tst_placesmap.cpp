#include <QBuffer>
#include <QDirIterator>
#include <QGeoCoordinate>
#include <QImage>
#include <QNetworkProxyFactory>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickImageProvider>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTcpServer>
#include <QTcpSocket>
#include <QTemporaryDir>
#include <QTest>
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

// Serves the same tile for every path.
class TileServer : public QTcpServer
{
    Q_OBJECT

public:
    TileServer()
    {
        QImage image(256, 256, QImage::Format_RGB32);
        image.fill(Qt::darkGreen);
        QBuffer buffer(&m_png);
        buffer.open(QIODevice::WriteOnly);
        image.save(&buffer, "PNG");
        connect(this, &QTcpServer::newConnection, this, [this] {
            while (QTcpSocket *socket = nextPendingConnection())
                connect(socket, &QTcpSocket::readyRead, socket, [this, socket] { answer(socket); });
        });
        listen(QHostAddress::LocalHost);
    }

    QString url() const { return u"http://127.0.0.1:%1/secret/tiles/"_s.arg(serverPort()); }

signals:
    void asked(const QString &path);

private:
    void answer(QTcpSocket *socket)
    {
        while (socket->canReadLine()) {
            const QByteArray line = socket->readLine();
            if (line.startsWith("GET "))
                emit asked(QString::fromLatin1(line.split(' ').at(1)));
            if (line == "\r\n")
                socket->write("HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: "
                              + QByteArray::number(m_png.size()) + "\r\n\r\n" + m_png);
        }
    }

    QByteArray m_png;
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

    void showsPlacesOnSeveralContinents()
    {
        TileServer server;
        QSignalSpy asked(&server, &TileServer::asked);
        show(server.url(), true, farApart);
        QTRY_VERIFY(asked.count() >= 4);
        for (const QString &count : {u"10"_s, u"7"_s, u"5"_s})
            QCOMPARE(opacityOf(m_root.get(), count), 1.0);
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

    void cleanup()
    {
        m_root.reset();
        m_window.reset();
        m_engine.reset();
    }

private:
    void show(const QString &tiles, bool kept, const QVariantList &shown = places)
    {
        m_engine = std::make_unique<QQmlEngine>();
        m_engine->addImageProvider(u"asset"_s, new Blank);
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(800, 600);
        QQmlComponent component(m_engine.get(), "Elea", "PlacesMap");
        m_root.reset(qobject_cast<QQuickItem *>(component.createWithInitialProperties(
            {{u"places"_s, shown}, {u"tiles"_s, tiles}, {u"emptyCache"_s, kept ? m_cache.filePath(u"map"_s) : QString()}, {u"width"_s, 800}, {u"height"_s, 600}})));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
    }

    // A map that keeps the pin where it is put, zoomed in enough to have north and south.
    QQuickItem *showPin(const QString &tiles)
    {
        m_engine = std::make_unique<QQmlEngine>();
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
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
};

QTEST_MAIN(TestPlacesMap)
#include "tst_placesmap.moc"
