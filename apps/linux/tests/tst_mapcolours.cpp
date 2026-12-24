#include "tileserver.h"

#include <QGeoCoordinate>
#include <QOffscreenSurface>
#include <QOpenGLContext>
#include <QOpenGLFramebufferObject>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickGraphicsDevice>
#include <QQuickItem>
#include <QQuickRenderControl>
#include <QQuickRenderTarget>
#include <QQuickWindow>
#include <QTemporaryDir>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <algorithm>
#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

namespace {

constexpr int kWidth = 400;
constexpr int kHeight = 300;

int spread(const QColor &color)
{
    const auto [least, most] = std::minmax({color.red(), color.green(), color.blue()});
    return most - least;
}

} // namespace

// What the graphics card draws of a map with a pin, whose tiles are plain green.
class TestMapColours : public QObject
{
    Q_OBJECT

private slots:
    void onlyTheTilesOfOpenStreetMapLoseTheirColour_data()
    {
        QTest::addColumn<bool>("onElea");
        QTest::addColumn<double>("left");
        QTest::newRow("of an Elea server") << true << 1.0;
        QTest::newRow("of OpenStreetMap") << false << 0.35;
    }

    void onlyTheTilesOfOpenStreetMapLoseTheirColour()
    {
        QFETCH(const bool, onElea);
        QFETCH(const double, left);
        QOpenGLContext context;
        QVERIFY(context.create());
        QOffscreenSurface surface;
        surface.setFormat(context.format());
        surface.create();
        QVERIFY(context.makeCurrent(&surface));
        QQuickWindow::setGraphicsApi(QSGRendererInterface::OpenGL);
        QQuickRenderControl control;
        QQuickWindow window(&control);
        window.setGraphicsDevice(QQuickGraphicsDevice::fromOpenGLContext(&context));
        window.resize(kWidth, kHeight);
        window.contentItem()->setSize(QSizeF(kWidth, kHeight));
        QVERIFY(control.initialize());
        QOpenGLFramebufferObject target(kWidth, kHeight);
        window.setRenderTarget(QQuickRenderTarget::fromOpenGLTexture(target.texture(), QSize(kWidth, kHeight)));

        TileServer server;
        QTemporaryDir cache;
        QVERIFY(cache.isValid());
        QQmlEngine engine;
        QQmlComponent component(&engine, "Elea", "PinMap");
        const std::unique_ptr<QObject> map(component.createWithInitialProperties(
            {{u"width"_s, kWidth}, {u"height"_s, kHeight}, {u"zoomLevel"_s, 4}, {u"tiles"_s, server.url()},
             {u"emptyCache"_s, cache.path()}, {u"onElea"_s, onElea}, {u"center"_s, QVariant::fromValue(QGeoCoordinate(48, 9))},
             {u"pin"_s, QVariant::fromValue(QGeoCoordinate(48, 9))}}));
        auto *item = qobject_cast<QQuickItem *>(map.get());
        QVERIFY2(item, qPrintable(component.errorString()));
        item->setParentItem(window.contentItem());

        const auto rendered = [&] {
            control.polishItems();
            control.beginFrame();
            control.sync();
            control.render();
            control.endFrame();
            context.makeCurrent(&surface);
            return target.toImage();
        };
        const auto tile = [&] { return rendered().pixelColor(50, 50); };
        QTRY_VERIFY(tile().green() > tile().red());
        // Tiles fade in.
        QTest::qWait(500);
        const QImage image = rendered();
        const QColor green = image.pixelColor(50, 50);
        const double kept = double(spread(green)) / spread(TileServer::color());
        QVERIFY2(qAbs(kept - left) < 0.02, qPrintable(u"%1 left of %2"_s.arg(kept).arg(green.name())));

        // The ring of the pin, beside its white dot.
        QCOMPARE(image.pixelColor(kWidth / 2 + 7, kHeight / 2), QColor(u"#4c8dff"_s));
        QCOMPARE(image.pixelColor(kWidth / 2, kHeight / 2), QColor(Qt::white));
        map->setProperty("visible", false);
        control.invalidate();
    }
};

QTEST_MAIN(TestMapColours)
#include "tst_mapcolours.moc"
