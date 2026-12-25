#include "assetinfo.h"
#include "assets.h"
#include "photolibrary.h"

#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickImageProvider>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

namespace {

constexpr quint32 kVideo = 1 << 1;

class Photos : public Assets
{
public:
    Photos()
    {
        setRows({{1, 1'797'681'600, 1'797'681'600, 2.0F, 0x808080, 0, 0, 0, 0},
                 {2, 1'797'681'000, 1'797'681'000, 2.0F, 0x808080, kVideo, 0, 0, 0}});
    }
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

rust::String text(const char *value)
{
    return value;
}

elea::bridge::Face face(const char *id, const char *name, double left)
{
    return {text(id), text(name), text(name), {left, 0.25, 0.1, 0.25}, true};
}

} // namespace

// The photo is twice as wide as high and fills the width of the window: 1000 by 500, 100 below its top.
class TestFaceLayer : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        QVERIFY(m_directory.isValid());
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
        m_engine = std::make_unique<QQmlEngine>();
        m_engine->addImageProvider(u"asset"_s, new Blank);
        m_photos = std::make_unique<Photos>();
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(1000, 700);
        QQmlComponent component(m_engine.get());
        component.setData(R"(
            import QtQuick
            import Elea
            Item {
                id: page
                required property Assets photos
                property alias viewer: viewer
                property alias info: known
                property alias faces: layer
                property alias menu: menu
                width: 1000
                height: 700
                Timeline { id: grid; anchors.fill: parent; assets: page.photos }
                Viewer { id: viewer; anchors.fill: parent; timeline: grid }
                AssetInfo { id: known }
                PersonActions { id: does }
                FaceLayer {
                    id: layer
                    anchors.fill: parent
                    photoViewer: viewer
                    info: known
                    actions: does
                    blurSource: grid
                    backdrop: grid
                    onElea: true
                    onMenuRequested: (face, tag) => menu.show(face, tag, false)
                }
                FaceMenu {
                    id: menu
                    actions: does
                    canChange: layer.canChange
                    onMoveRequested: face => layer.draw(face)
                }
            })",
                          {});
        m_root.reset(qobject_cast<QQuickItem *>(component.createWithInitialProperties(
            {{u"photos"_s, QVariant::fromValue<Assets *>(m_photos.get())}})));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_viewer = m_root->property("viewer").value<QQuickItem *>();
        m_layer = m_root->property("faces").value<QQuickItem *>();
        m_info = m_root->property("info").value<AssetInfo *>();
        QVERIFY(m_viewer && m_layer && m_info);
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
        QTest::mouseMove(m_window.get(), QPoint(500, 690));
        know({face("ada", "Ada", 0.2), face("someone", "", 0.6)});
        open(0);
    }

    void cleanup()
    {
        m_root.reset();
        m_window.reset();
        m_photos.reset();
        m_engine.reset();
        m_library.reset();
    }

    void showsNothingUntilAFaceIsPointedAt()
    {
        QCOMPARE(tags(), QStringList());
        QCOMPARE(frames(), QList<QRectF>());

        point(250, 250);
        QTRY_COMPARE(tags(), QStringList{u"Ada"_s});
        QTRY_COMPARE(frames(), (QList<QRectF>{{200, 225, 100, 125}}));
        // On the way from the face to its name nothing goes.
        const QPoint tag = middleOf(u"Ada"_s);
        QVERIFY(tag.y() > 350);
        point(tag.x(), 353);
        point(tag.x(), tag.y());
        QCOMPARE(tags(), QStringList{u"Ada"_s});

        point(650, 250);
        QTRY_COMPARE(tags(), QStringList{u"Add name…"_s});
        point(500, 550);
        QTRY_COMPARE(tags(), QStringList());
    }

    void showsAllNamesUntilTheViewerCloses()
    {
        call("toggleNames");
        QTRY_COMPARE(tags(), (QStringList{u"Ada"_s, u"Add name…"_s}));
        call("toggleNames");
        QTRY_COMPARE(tags(), QStringList());

        call("toggleNames");
        QMetaObject::invokeMethod(m_viewer, "close");
        QTRY_VERIFY(!m_viewer->isVisible());
        open(0);
        QCOMPARE(tags(), QStringList());
    }

    void marksTheFaceTheInfoPanelPointsAt()
    {
        m_layer->setProperty("marked", u"someone"_s);
        QTRY_COMPARE(tags(), QStringList{u"Add name…"_s});
        m_layer->setProperty("marked", QString());
        QTRY_COMPARE(tags(), QStringList());
    }

    void leavesOutWhomACropCutAway()
    {
        auto away = face("cem", "Cem", 1);
        away.place = {1, 0.5, 0, 0};
        know({face("ada", "Ada", 0.2), away}, "cropped");
        call("toggleNames");
        QTRY_COMPARE(tags(), QStringList{u"Ada"_s});
    }

    void aFaceStillZoomsAndMoves()
    {
        point(250, 250);
        QTRY_COMPARE(tags(), QStringList{u"Ada"_s});
        QTest::mouseDClick(m_window.get(), Qt::LeftButton, {}, QPoint(250, 250));
        QTRY_VERIFY(m_viewer->property("zoom").toReal() > 2);
        const auto photo = [this] { return m_viewer->property("photoRect").toRectF(); };
        QRectF before;
        QTRY_VERIFY(std::exchange(before, photo()) == photo());
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, QPoint(250, 250));
        for (int x = 240; x >= 200; x -= 10)
            QTest::mouseMove(m_window.get(), QPoint(x, 250), 10);
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, QPoint(200, 250));
        QTRY_VERIFY(photo().x() < before.x());
    }

    void aNameOpensWhatCanBeDone()
    {
        call("toggleNames");
        QTRY_COMPARE(tags().size(), 2);
        // With the keyboard, too.
        m_layer->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Tab);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QTRY_COMPARE(menu(), (QStringList{u"Show photos of Ada"_s, u"Somebody else…"_s, u"Not Ada"_s, u"Use as cover photo"_s,
                                          u"Move frame…"_s, u"Remove frame"_s}));
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_COMPARE(menu(), QStringList());

        click(middleOf(u"Add name…"_s));
        QTRY_COMPARE(menu(), (QStringList{u"Add name…"_s, u"Move frame…"_s, u"Remove frame"_s}));
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_COMPARE(menu(), QStringList());

        // In the trash a photo is only looked at.
        m_layer->setProperty("canChange", false);
        click(middleOf(u"Ada"_s));
        QTRY_COMPARE(menu(), QStringList{u"Show photos of Ada"_s});
    }

    void somebodyIsFramedOnAPhotoWithoutAnyFace()
    {
        know({});
        call("toggleNames");
        QVERIFY(m_layer->property("named").toBool());
        QCOMPARE(tags(), QStringList());
        draw();
        QTRY_VERIFY(drawing());
    }

    void nothingAppearsOnImmich()
    {
        call("toggleNames");
        QTRY_COMPARE(tags().size(), 2);
        m_layer->setProperty("onElea", false);
        QTRY_COMPARE(tags(), QStringList());
        point(250, 250);
        call("toggleNames");
        draw();
        QTest::qWait(50);
        QCOMPARE(tags(), QStringList());
        QVERIFY(!drawing());
    }

    void nothingAppearsOnAVideo()
    {
        open(1);
        QVERIFY(m_viewer->property("video").toBool());
        call("toggleNames");
        draw();
        QTest::qWait(50);
        QCOMPARE(tags(), QStringList());
        QVERIFY(!drawing());
    }

    void drawsAFrameWithTheMouse()
    {
        draw();
        QVERIFY(drawing());
        // Names are out of the way meanwhile.
        QTRY_COMPARE(tags(), QStringList());
        QVERIFY(editor()->property("place").toRectF().isEmpty());
        drag({400, 200}, {500, 300});
        QCOMPARE(editor()->property("place").toRectF(), QRectF(0.4, 0.2, 0.1, 0.2));
        // By a corner, and by the frame itself.
        drag({500, 300}, {550, 350});
        QCOMPARE(editor()->property("place").toRectF(), QRectF(0.4, 0.2, 0.15, 0.3));
        drag({450, 250}, {550, 250});
        QCOMPARE(editor()->property("place").toRectF(), QRectF(0.5, 0.2, 0.15, 0.3));
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QVERIFY(!drawing());
    }

    void drawsAFrameWithTheKeys()
    {
        draw();
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        const auto place = [this] { return editor()->property("place").toRectF(); };
        const QRectF first = place();
        QVERIFY(!first.isEmpty());
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QCOMPARE(place().x(), first.x() + 0.008);
        QCOMPARE(place().width(), first.width());
        QTest::keyClick(m_window.get(), Qt::Key_Down, Qt::ShiftModifier);
        QVERIFY(place().height() > first.height());
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        // Asks who it is, and forgets the frame when that is left open.
        QTRY_VERIFY(visible(u"Who is this?"_s));
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!visible(u"Who is this?"_s));
        QVERIFY(drawing());
    }

    void startsAnewInAnotherPicture()
    {
        draw();
        drag({400, 200}, {500, 300});
        know({face("ada", "Ada", 0.2)});
        QVERIFY2(!editor()->property("place").toRectF().isEmpty(), "somebody else was removed, the picture is the same");
        know({face("ada", "Ada", 0.7)}, "turned");
        QVERIFY(drawing());
        QVERIFY(editor()->property("place").toRectF().isEmpty());
    }

    void movesAFrame()
    {
        const QVariant ada = m_info->faces().constFirst();
        draw(ada);
        QCOMPARE(editor()->property("place").toRectF(), QRectF(0.2, 0.25, 0.1, 0.25));
        drag({250, 250}, {350, 250});
        QCOMPARE(editor()->property("place").toRectF(), QRectF(0.3, 0.25, 0.1, 0.25));
        know({face("ada", "Ada", 0.7)}, "turned");
        QVERIFY(drawing());
        QCOMPARE(editor()->property("place").toRectF(), QRectF(0.7, 0.25, 0.1, 0.25));
        // Not in the picture any more, or gone altogether.
        auto away = face("ada", "Ada", 1);
        away.place = {1, 0.5, 0, 0};
        know({away}, "cropped");
        QVERIFY(!drawing());

        know({face("ada", "Ada", 0.2)});
        draw(m_info->faces().constFirst());
        QVERIFY(drawing());
        know({});
        QVERIFY(!drawing());
    }

    void aFrameLeftWhereItWasIsNoChange()
    {
        QSignalSpy failed(m_library.get(), &PhotoLibrary::changeFailed);
        draw(m_info->faces().constFirst());
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QVERIFY(!drawing());
        QCOMPARE(failed.count(), 0);

        // One that cannot be kept stays, to be tried again.
        draw(m_info->faces().constFirst());
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QVERIFY(drawing());
        QCOMPARE(failed.count(), 1);
    }

    void stopsWithTheViewer()
    {
        draw();
        QVERIFY(drawing());
        QMetaObject::invokeMethod(m_viewer, "close");
        QTRY_VERIFY(!drawing());
    }

private:
    void know(std::initializer_list<elea::bridge::Face> faces, const char *picture = "") const
    {
        elea::bridge::PhotoFaces found{text(picture), true, {}};
        for (const auto &face : faces)
            found.faces.push_back(face);
        m_info->setFaces(found);
    }

    void open(int index) const
    {
        QMetaObject::invokeMethod(m_viewer, "show", Q_ARG(QVariant, index));
        QTRY_VERIFY(m_viewer->property("settled").toBool());
    }

    void call(const char *function) const
    {
        QVERIFY(QMetaObject::invokeMethod(m_layer, function));
    }

    void draw(const QVariant &face = QVariant::fromValue(nullptr)) const
    {
        QVERIFY(QMetaObject::invokeMethod(m_layer, "draw", Q_ARG(QVariant, face)));
    }

    bool drawing() const
    {
        return m_layer->property("drawing").toBool();
    }

    QQuickItem *editor() const
    {
        // One that made way for another lives on for a moment.
        for (QQuickItem *item : visibleItems()) {
            if (item->objectName() == u"faceEditor")
                return item;
        }
        qFatal("Nothing is drawn");
    }

    QList<QQuickItem *> visibleItems() const
    {
        QList<QQuickItem *> found;
        QList<QQuickItem *> open{m_window->contentItem()};
        while (!open.isEmpty()) {
            QQuickItem *item = open.takeFirst();
            if (!item->isVisible() || item->opacity() == 0)
                continue;
            found.append(item);
            open.append(item->childItems());
        }
        return found;
    }

    QStringList textsOf(const std::function<bool(const QQuickItem *)> &wanted) const
    {
        QStringList found;
        for (const QQuickItem *item : visibleItems()) {
            if (wanted(item))
                found.append(item->property("text").toString());
        }
        return found;
    }

    QStringList tags() const
    {
        return textsOf([](const QQuickItem *item) { return item->objectName() == u"tag"; });
    }

    QStringList menu() const
    {
        return textsOf([](const QQuickItem *item) { return item->inherits("QQuickMenuItem"); });
    }

    bool visible(const QString &title) const
    {
        return std::ranges::any_of(visibleItems(),
                                   [&](const QQuickItem *item) { return item->property("text").toString() == title; });
    }

    QList<QRectF> frames() const
    {
        QList<QRectF> found;
        for (const QQuickItem *item : visibleItems()) {
            if (item->objectName() == u"frame")
                found.append(QRectF(item->position(), item->size()));
        }
        return found;
    }

    QPoint middleOf(const QString &tag) const
    {
        for (const QQuickItem *item : visibleItems()) {
            if (item->objectName() == u"tag" && item->property("text").toString() == tag)
                return item->mapToScene(QPointF(item->width() / 2, item->height() / 2)).toPoint();
        }
        qFatal("No tag says %s", qPrintable(tag));
    }

    void point(int x, int y) const
    {
        QTest::mouseMove(m_window.get(), QPoint(x, y));
    }

    void click(QPoint position) const
    {
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, position);
    }

    void drag(QPoint from, QPoint to) const
    {
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, from);
        QTest::mouseMove(m_window.get(), (from + to) / 2);
        QTest::mouseMove(m_window.get(), to);
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, to);
    }

    const QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<Photos> m_photos;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
    QQuickItem *m_viewer = nullptr;
    QQuickItem *m_layer = nullptr;
    AssetInfo *m_info = nullptr;
};

QTEST_MAIN(TestFaceLayer)
#include "tst_facelayer.moc"
