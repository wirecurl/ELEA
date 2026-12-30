#include "assetinfo.h"
#include "fullpicture.h"
#include "photolibrary.h"
#include "photoversions.h"
#include "stackassets.h"

#include <QElapsedTimer>
#include <QMutex>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickImageProvider>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <algorithm>
#include <cmath>
#include <functional>
#include <iterator>
#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

namespace {

// Image.Ready and Image.Error.
constexpr int kReady = 1;
constexpr int kFailed = 3;
constexpr quint32 kFavorite = 1;
constexpr quint32 kVideo = 1 << 1;
constexpr quint32 kAlbumOnly = 1 << 7;
// The first the library gives to what others show in an album.
constexpr qint64 kFirstShown = qint64(1) << 52;

elea::bridge::AssetRow photo(qint64 key, quint32 flags = 0, float ratio = 1.5F)
{
    return {key, 1'797'681'600 - key * 60, 1'797'681'600 - key * 60, ratio, 0x808080, flags, 0, 0, 0};
}

// A view that shows each list of photos as one: a stack, behind its key photo or else its first.
class View : public Assets
{
public:
    struct Pile
    {
        std::vector<elea::bridge::AssetRow> photos;
        qint64 keyPhoto = -1;
    };

    void show(std::vector<Pile> piles)
    {
        m_piles = std::move(piles);
        rust::Vec<elea::bridge::AssetRow> rows;
        for (const Pile &pile : m_piles) {
            const auto key = std::ranges::find(pile.photos, pile.keyPhoto, &elea::bridge::AssetRow::key);
            elea::bridge::AssetRow tile = key == pile.photos.end() ? pile.photos.front() : *key;
            tile.stack = pile.photos.size() > 1 ? quint32(pile.photos.size()) : 0;
            rows.push_back(tile);
        }
        setRows(rows);
    }

    elea::bridge::Stack stackOf(qint64 key) const override
    {
        elea::bridge::Stack stack{{}, -1};
        for (const Pile &pile : m_piles) {
            const auto holds = [&pile](qint64 wanted) {
                return std::ranges::any_of(pile.photos, [wanted](const auto &row) { return row.key == wanted; });
            };
            if (!holds(key) || pile.photos.size() < 2)
                continue;
            std::ranges::copy(pile.photos, std::back_inserter(stack.photos));
            if (holds(pile.keyPhoto))
                stack.key_photo = pile.keyPhoto;
        }
        return stack;
    }

private:
    std::vector<Pile> m_piles;
};

// Has all pictures, square ones, but untouched files and those in the sizes it is told not to have.
class Blank : public QQuickImageProvider
{
public:
    void miss(const QStringList &sizes)
    {
        const QMutexLocker lock(&m_mutex);
        m_missing = sizes;
    }

    Blank()
        : QQuickImageProvider(Image)
    {
    }

    QImage requestImage(const QString &id, QSize *, const QSize &) override
    {
        const QMutexLocker lock(&m_mutex);
        if (m_missing.contains(id.section(u'/', 1, 1)))
            return {};
        QImage image(8, 8, QImage::Format_RGB32);
        image.fill(Qt::gray);
        return image;
    }

private:
    QMutex m_mutex;
    QStringList m_missing{u"untouched"_s};
};

} // namespace

// The viewer over a timeline whose photos the test sets.
class TestViewer : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        QVERIFY(m_directory.isValid());
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
        m_engine = std::make_unique<QQmlEngine>();
        m_pictures = new Blank;
        m_engine->addImageProvider(u"asset"_s, m_pictures);
        m_view = std::make_unique<View>();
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
                property alias strip: strip
                property alias info: known
                property alias badge: badge
                property alias controls: controls
                width: 1000
                height: 700
                Timeline { id: grid; anchors.fill: parent; assets: page.photos }
                Viewer { id: viewer; anchors.fill: parent; timeline: grid }
                StackStrip {
                    id: strip
                    source: grid
                    backdrop: grid
                    stack: viewer.stack
                    current: viewer.member
                    canChange: true
                    onChosen: index => viewer.showMember(index)
                }
                AssetInfo { id: known }
                EditBadge { id: badge; info: known; original: viewer.original }
                VideoControls {
                    id: controls
                    width: 500
                    source: grid
                    backdrop: grid
                    player: viewer.player
                    offersOriginal: viewer.offersOriginal
                    playsOriginal: viewer.playsOriginal
                    onQualityChosen: original => viewer.playOriginal(original)
                }
            })",
                          {});
        m_root.reset(qobject_cast<QQuickItem *>(component.createWithInitialProperties(
            {{u"photos"_s, QVariant::fromValue<Assets *>(m_view.get())}})));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_viewer = m_root->property("viewer").value<QQuickItem *>();
        QVERIFY(m_viewer);
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
    }

    void cleanup()
    {
        m_root.reset();
        m_window.reset();
        m_view.reset();
        m_engine.reset();
        m_library.reset();
    }

    void stepsFromTileToTile()
    {
        m_view->show({burst(), single(20)});
        open(0);
        QCOMPARE(shown(), 11);
        QCOMPARE(member(), 1);
        call("step", 1);
        QCOMPARE(shown(), 20);
        QCOMPARE(member(), -1);
        call("step", -1);
        QCOMPARE(shown(), 11);
    }

    void stepsThroughAStack()
    {
        m_view->show({single(5), burst(), single(20)});
        open(1);
        call("showMember", 2);
        QCOMPARE(shown(), 12);
        call("showMember", 3);
        QCOMPARE(shown(), 12);
        call("showMember", 0);
        QCOMPARE(shown(), 10);
        QCOMPARE(m_viewer->property("index").toInt(), 1);
        call("showMember", -1);
        QCOMPARE(shown(), 10);
        call("step", 1);
        QCOMPARE(shown(), 20);
    }

    void readsThePhotoShownAfreshAtTheSamePlace()
    {
        // The second photo of both stacks is shown, which are of the same size.
        m_view->show({{{photo(10), photo(11, 0, 0.5F)}, 11}, {{photo(20), photo(21, kVideo, 2.0F)}, 21}});
        QSignalSpy playing(m_viewer, SIGNAL(videoChanged()));
        open(0);
        QCOMPARE(m_viewer->property("aspect").toReal(), 0.5);
        QCOMPARE(playing.count(), 0);
        call("step", 1);
        QCOMPARE(shown(), 21);
        QCOMPARE(m_viewer->property("aspect").toReal(), 2.0);
        QVERIFY(m_viewer->property("video").toBool());
    }

    void keepsTheQualityOfAVideoUntilItCloses()
    {
        const auto video = [](qint64 key) { return View::Pile{{photo(key, kVideo)}, -1}; };
        const auto offered = [this] { return m_viewer->property("offersOriginal").toBool(); };
        const auto original = [this] { return m_viewer->property("playsOriginal").toBool(); };
        const auto choose = [this](bool wanted) {
            QVERIFY(QMetaObject::invokeMethod(m_viewer, "playOriginal", Q_ARG(bool, wanted)));
        };
        m_view->show({video(20), video(21)});
        open(0);
        QVERIFY(!offered());
        choose(true);
        QVERIFY(!original());

        emit m_library->originalFound(QUrl(u"http://127.0.0.1/another"_s));
        QVERIFY(!offered());
        // Without an account the address is empty.
        emit m_library->originalFound(QUrl());
        QVERIFY(offered());
        QVERIFY(!original());
        choose(true);
        QVERIFY(original());

        call("step", 1);
        QVERIFY(!offered());
        QVERIFY(!original());
        call("step", -1);
        QVERIFY(offered());
        QVERIFY(original());
        choose(false);
        QVERIFY(!original());
        choose(true);

        QVERIFY(QMetaObject::invokeMethod(m_viewer, "close"));
        QTRY_VERIFY(!m_viewer->isVisible());
        open(0);
        QVERIFY(!offered());
        QVERIFY(!original());
    }

    void theControlsOfAVideoOfferItsOriginal()
    {
        auto *controls = m_root->property("controls").value<QQuickItem *>();
        QVERIFY(controls);
        auto *button = controls->findChild<QQuickItem *>(u"quality"_s);
        QVERIFY(button);
        m_view->show({{{photo(20, kVideo)}, -1}});
        open(0);
        QVERIFY(!button->isVisible());
        emit m_library->originalFound(QUrl());
        QVERIFY(button->isVisible());

        QTRY_VERIFY(button->x() > controls->width() / 2);
        controls->setZ(1);
        click(button);
        QTRY_VERIFY(controls->property("choosing").toBool());
        QObject *menu = controls->findChild<QObject *>(u"qualityMenu"_s);
        QVERIFY(menu);
        QCOMPARE(menu->property("count").toInt(), 2);
        const auto row = [menu](int index) {
            QQuickItem *item = nullptr;
            QMetaObject::invokeMethod(menu, "itemAt", Q_RETURN_ARG(QQuickItem *, item), Q_ARG(int, index));
            return item;
        };
        QCOMPARE(row(0)->property("text").toString(), u"Light version"_s);
        QVERIFY(row(0)->property("ticked").toBool());
        QCOMPARE(row(1)->property("text").toString(), u"Original quality"_s);
        QVERIFY(!row(1)->property("ticked").toBool());
        QTRY_COMPARE(menu->property("opened").toBool(), true);
        click(row(1));
        QTRY_VERIFY(m_viewer->property("playsOriginal").toBool());
        QTRY_VERIFY(!controls->property("choosing").toBool());
        QVERIFY(row(1)->property("ticked").toBool());
        QVERIFY(!row(0)->property("ticked").toBool());
    }

    void movesOnWithinTheStackFirst()
    {
        m_view->show({single(5), burst(), single(20)});
        open(1);
        m_view->show({single(5), {{photo(10), photo(12)}, 11}, single(20)});
        QCOMPARE(shown(), 12);
        QCOMPARE(member(), 1);
        // The last of the stack goes back to the one before; alone, that is no stack any more.
        m_view->show({single(5), single(10), single(20)});
        QCOMPARE(shown(), 10);
        QCOMPARE(member(), -1);
        m_view->show({single(5), single(20)});
        QCOMPARE(shown(), 20);
        m_view->show({single(5)});
        QCOMPARE(shown(), 5);
        QVERIFY(m_viewer->isVisible());
        m_view->show({});
        QVERIFY(!m_viewer->isVisible());
    }

    void leavesWhatIsNoLongerShared()
    {
        const auto shared = [](qint64 index) { return View::Pile{{photo(kFirstShown + index, kAlbumOnly)}, -1}; };
        m_view->show({shared(0), shared(1), shared(2)});
        open(1);
        QCOMPARE(shown(), kFirstShown + 1);
        // Another change of the album leaves the photo open.
        m_view->show({single(5), shared(0), shared(1), shared(2)});
        QCOMPARE(shown(), kFirstShown + 1);
        QCOMPARE(m_viewer->property("index").toInt(), 2);
        m_view->show({single(5), shared(0), shared(2)});
        QCOMPARE(shown(), kFirstShown + 2);
        m_view->show({single(5)});
        QVERIFY(!m_viewer->isVisible());
    }

    void knowsNoOriginalOfWhatOthersShow()
    {
        m_view->show({single(5), {{photo(kFirstShown, kAlbumOnly)}, -1}});
        m_viewer->setProperty("onElea", true);
        open(0);
        QVERIFY(m_viewer->property("knowsOriginal").toBool());
        call("step", 1);
        QVERIFY(m_viewer->property("albumOnly").toBool());
        QVERIFY(!m_viewer->property("knowsOriginal").toBool());
    }

    void takesTheShapeOfAPhotoTurnedElsewhere()
    {
        m_view->show({single(5), single(20)});
        open(1);
        QVERIFY(m_viewer->setProperty("zoom", 3));
        m_view->show({single(5), single(20)});
        QCOMPARE(m_viewer->property("zoom").toReal(), 3.0);
        m_view->show({single(5), {{photo(20, 0, 0.5F)}, -1}});
        QCOMPARE(shown(), 20);
        QTRY_COMPARE(m_viewer->property("aspect").toReal(), 0.5);
        QCOMPARE(m_viewer->property("zoom").toReal(), 1.0);
    }

    void showsWhatStandsInWholeUntilTheServerIsBack()
    {
        m_pictures->miss({u"full"_s});
        // What is kept of it is square, as before it was cropped to this.
        m_view->show({{{photo(5, 0, 2.0F)}, -1}});
        open(0);
        auto *kept = m_viewer->findChild<QQuickItem *>(u"preview"_s);
        auto *full = m_viewer->findChild<QQuickItem *>(u"full"_s);
        QTRY_COMPARE(full->property("status").toInt(), kFailed);
        QCOMPARE(kept->property("status").toInt(), kReady);
        QTRY_VERIFY(m_viewer->property("settled").toBool());
        QCOMPARE(kept->width(), 2 * kept->height());
        QCOMPARE(kept->property("paintedWidth").toReal(), kept->height());
        QCOMPARE(kept->property("paintedHeight").toReal(), kept->height());

        m_pictures->miss({});
        emit m_library->problemChanged();
        QTRY_COMPARE(full->property("status").toInt(), kReady);
        QTRY_COMPARE(full->opacity(), 1.0);
    }

    void switchesToTheOriginalAndBack()
    {
        m_view->show({single(5), single(20)});
        openEdited(0, {u"unedited"_s});
        press();
        QTRY_VERIFY(m_viewer->property("originalShown").toBool());
        QCOMPARE(note(), u"Original"_s);
        // As the picture of the test is.
        QCOMPARE(m_viewer->property("aspect").toReal(), 1.0);
        QVERIFY(!m_viewer->property("settled").toBool());
        press();
        QVERIFY(!m_viewer->property("originalShown").toBool());
        QCOMPARE(m_viewer->property("aspect").toReal(), 1.5);
        QCOMPARE(note(), QString());

        press();
        QTRY_VERIFY(m_viewer->property("originalShown").toBool());
        call("step", 1);
        QVERIFY(!m_viewer->property("originalShown").toBool());
    }

    void holdingShowsTheOriginalForAGlance()
    {
        m_view->show({single(5)});
        openEdited(0, {u"unedited"_s});
        QVERIFY(QMetaObject::invokeMethod(peek(), "press"));
        QTRY_VERIFY(m_viewer->property("originalShown").toBool());
        QTest::qWait(400);
        QVERIFY(QMetaObject::invokeMethod(peek(), "release"));
        QVERIFY(!m_viewer->property("originalShown").toBool());
    }

    void goesCloseUpAndBack()
    {
        m_view->show({single(5)});
        open(0);
        const auto photo = [this] { return m_viewer->property("photoRect").toRectF(); };
        const QRectF whole = m_viewer->property("target").toRectF();
        QTRY_COMPARE(photo(), whole);
        QVERIFY(QMetaObject::invokeMethod(m_viewer, "toggleZoom", Q_ARG(QVariant, {}), Q_ARG(QVariant, {})));
        QVERIFY(m_viewer->property("zoomed").toBool());
        QVERIFY(qAbs(photo().width() - 2.5 * whole.width()) < 0.5);
        QVERIFY2((photo().center() - whole.center()).manhattanLength() < 0.5, "the middle stays");
        QVERIFY(QMetaObject::invokeMethod(m_viewer, "toggleZoom", Q_ARG(QVariant, {}), Q_ARG(QVariant, {})));
        QCOMPARE(photo(), whole);
    }

    void aPhotoCloseUpHasAllItsPixels()
    {
        m_view->show({single(5), single(20)});
        const auto zoom = [this] {
            QVERIFY(QMetaObject::invokeMethod(m_viewer, "toggleZoom", Q_ARG(QVariant, {}), Q_ARG(QVariant, {})));
        };
        const auto note = [this] { return m_viewer->property("detailNote").toString(); };
        const auto *detail = m_viewer->findChild<QQuickItem *>(u"detail"_s);
        const auto *full = m_viewer->findChild<QQuickItem *>(u"full"_s);
        auto *picture = m_viewer->findChild<FullPicture *>();
        QVERIFY(detail && full && picture);
        // Immich has none.
        open(0);
        QTRY_COMPARE(full->property("status").toInt(), kReady);
        QTRY_COMPARE(m_viewer->property("photoRect").toRectF(), m_viewer->property("target").toRectF());
        zoom();
        QVERIFY(!detail->isVisible());
        QCOMPARE(picture->status(), FullPicture::Status::None);
        zoom();

        m_viewer->setProperty("onElea", true);
        QCOMPARE(picture->status(), FullPicture::Status::None);
        zoom();
        QVERIFY(detail->isVisible());
        QCOMPARE(note(), u"Loading full size"_s);
        // Nobody is signed in.
        QTRY_COMPARE(picture->status(), FullPicture::Status::Failed);
        QCOMPARE(note(), u"The full size couldn’t be loaded. This is the preview."_s);

        QImage halves(3000, 2000, QImage::Format_RGBX8888);
        halves.fill(QColor(200, 30, 30));
        for (int y = 0; y < halves.height(); ++y) {
            for (int x = halves.width() / 2; x < halves.width(); ++x)
                halves.setPixelColor(x, y, QColor(30, 30, 200));
        }
        picture->setImage(halves);
        QCOMPARE(note(), QString());
        const auto shows = [&](int from, int to, QColor color) {
            const QImage seen = m_window->grabWindow();
            for (int x = from; x < to; ++x) {
                const QColor pixel = seen.pixelColor(x, 340);
                if (qAbs(pixel.red() - color.red()) > 2 || qAbs(pixel.blue() - color.blue()) > 2)
                    return false;
            }
            return true;
        };
        // Also where one tile ends and the next one begins.
        QTRY_VERIFY(shows(0, 498, QColor(200, 30, 30)) && shows(502, 1000, QColor(30, 30, 200)));
        // Large ones may come as close as others.
        picture->setImage(QImage(20000, 10, QImage::Format_RGBX8888));
        QVERIFY(m_viewer->property("maxZoom").toReal() > 19);

        // It is there only while it is needed.
        zoom();
        QCOMPARE(picture->status(), FullPicture::Status::None);
        zoom();
        QCOMPARE(picture->status(), FullPicture::Status::Loading);
        call("step", 1);
        QCOMPARE(picture->status(), FullPicture::Status::None);
    }

    void theOriginalShowsTheSamePartOfAZoomedPhoto()
    {
        m_view->show({single(5)});
        // The right half of the original, from top to bottom.
        QMatrix4x4 map;
        map.translate(0.5F, 0);
        map.scale(0.5F, 1);
        openEdited(0, {u"unedited"_s}, map);
        QTRY_COMPARE(m_viewer->property("photoRect").toRectF().height(), 700 / 1.05);
        QVERIFY(QMetaObject::invokeMethod(m_viewer, "zoomAt", Q_ARG(QVariant, 6), Q_ARG(QVariant, 100), Q_ARG(QVariant, 100)));
        const QRectF edited = m_viewer->property("photoRect").toRectF();
        press();
        QTRY_VERIFY(m_viewer->property("originalShown").toBool());
        const QRectF original = m_viewer->property("photoRect").toRectF();
        QVERIFY(qAbs(original.width() - 2 * edited.width()) < 0.5);
        QVERIFY(qAbs(original.center().x() - edited.left()) < 0.5);
        press();
        const QRectF back = m_viewer->property("photoRect").toRectF();
        QVERIFY(qAbs(back.width() - edited.width()) < 0.5);
        QVERIFY(qAbs(back.x() - edited.x()) < 0.5 && qAbs(back.y() - edited.y()) < 0.5);
    }

    void theOriginalOfAPhotoInPerspectiveIsAsLargeAroundTheSameSpot()
    {
        m_view->show({single(5)});
        // Whose right side is further away.
        const QMatrix4x4 map(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0.5F, 0, 0, 1);
        openEdited(0, {u"unedited"_s}, map);
        QTRY_COMPARE(m_viewer->property("photoRect").toRectF().height(), 700 / 1.05);
        const QPointF middle(500, 350);
        QVERIFY(QMetaObject::invokeMethod(m_viewer, "zoomAt", Q_ARG(QVariant, 6), Q_ARG(QVariant, 350), Q_ARG(QVariant, 350)));
        const auto place = [&] {
            const QRectF rect = m_viewer->property("photoRect").toRectF();
            return QPointF((middle.x() - rect.x()) / rect.width(), (middle.y() - rect.y()) / rect.height());
        };
        const QRectF edited = m_viewer->property("photoRect").toRectF();
        const QPointF spot = place();
        press();
        QTRY_VERIFY(m_viewer->property("originalShown").toBool());
        const QPointF there = place();
        const double depth = 1 + 0.5 * spot.x();
        QVERIFY(qAbs(there.x() - spot.x() / depth) < 0.001 && qAbs(there.y() - spot.y() / depth) < 0.001);
        // By how much it moves along, across the picture; the one of the test is square.
        const double share = std::hypot(1, -0.5 * spot.y()) / (depth * depth);
        const double width = m_viewer->property("photoRect").toRectF().width();
        QVERIFY2(qAbs(width - edited.width() / share) < 2, qPrintable(u"%1 for %2"_s.arg(width).arg(edited.width() / share)));
        press();
        const QRectF back = m_viewer->property("photoRect").toRectF();
        QVERIFY(qAbs(back.width() - edited.width()) < 2 && qAbs(back.x() - edited.x()) < 2);
    }

    void anotherVersionIsSeenInPlaceOfThePhoto()
    {
        m_view->show({single(1), single(2)});
        PhotoVersions versions;
        versions.setKey(1);
        m_viewer->setProperty("versions", QVariant::fromValue(&versions));
        open(0);
        QTRY_VERIFY(m_viewer->property("settled").toBool());
        auto *full = m_viewer->findChild<QQuickItem *>(u"full"_s);
        auto *layer = m_viewer->findChild<QQuickItem *>(u"version"_s);
        QVERIFY(full && layer && !layer->isVisible());
        QTRY_COMPARE(full->opacity(), 1.0);
        const auto shape = [this] {
            const QRectF rect = m_viewer->property("photoRect").toRectF();
            return rect.width() / rect.height();
        };
        const auto picture = [](int width, int height) {
            QImage image(width, height, QImage::Format_RGBX8888);
            image.fill(Qt::red);
            return image;
        };
        const QByteArray edit = R"({"mirrored":false,"quarterTurns":1,"straighten":0,"crop":{"left":0,"top":0,"width":1,"height":1}})";
        const QByteArray kept = R"([{"name":"Turned","edit":)" + edit + R"(,"style":null}])";
        const QByteArray turned = R"({"edit":)" + edit + "}";
        const rust::Str list(kept.constData(), size_t(kept.size()));
        versions.setStates(elea::bridge::photo_states_of("", list));
        versions.setOpen(true);
        versions.pick(0);
        QVERIFY(m_viewer->property("settled").toBool());
        versions.setPicture(picture(200, 300));
        QVERIFY(layer->isVisible() && !m_viewer->property("settled").toBool());
        QVERIFY(qAbs(shape() - 2.0 / 3) < 0.01);

        // Close up it stays there while another one of its shape is looked at.
        QVERIFY(QMetaObject::invokeMethod(m_viewer, "toggleZoom", Q_ARG(QVariant, 100), Q_ARG(QVariant, 100)));
        QVERIFY(m_viewer->property("zoomed").toBool());
        versions.setStates(elea::bridge::photo_states_of("", list));
        QVERIFY(m_viewer->property("zoomed").toBool());

        // Once it was chosen it stays until the photo has another picture itself.
        versions.setStates(elea::bridge::photo_states_of({turned.constData(), size_t(turned.size())}, list));
        QVERIFY(layer->isVisible());
        m_viewer->setProperty("outdated", QUrl(u"image://asset/1/full/before"_s));
        versions.setStates(elea::bridge::photo_states_of({turned.constData(), size_t(turned.size())}, list));
        QVERIFY(!layer->isVisible() && !versions.picture());
        QVERIFY(m_viewer->property("settled").toBool() && !m_viewer->property("zoomed").toBool());
        QVERIFY(qAbs(shape() - 1.5) < 0.01);

        versions.pick(1);
        versions.setPicture(picture(300, 200));
        QVERIFY(layer->isVisible());
        QVERIFY(QMetaObject::invokeMethod(m_viewer, "close"));
        QVERIFY(!layer->isVisible() && !versions.isOpen());
        m_viewer->setProperty("versions", QVariant::fromValue<PhotoVersions *>(nullptr));
    }

    void saysThatAnUneditedPhotoIsTheOriginal()
    {
        m_view->show({single(5)});
        openEdited(0, {});
        press();
        QCOMPARE(note(), u"This is the original, nothing is edited."_s);
        QVERIFY(!m_viewer->property("originalShown").toBool());
        // It is there to be read, however short the press was, and goes by itself.
        press();
        QVERIFY(!note().isEmpty());
        QTRY_VERIFY(note().isEmpty());
    }

    void aBadgeTellsOfTheEditAndSwitchesToTheOriginal()
    {
        using elea::bridge::EditStatus;
        auto *info = m_root->property("info").value<AssetInfo *>();
        auto *badge = m_root->property("badge").value<QQuickItem *>();
        QVERIFY(info && badge);
        const auto states = [badge] {
            QStringList found;
            for (const char *state : {"needed", "edited", "pending", "failed"}) {
                if (badge->property(state).toBool())
                    found.append(QString::fromLatin1(state));
            }
            return found;
        };
        m_view->show({single(5)});
        openEdited(0, {});
        QCOMPARE(states(), QStringList());

        openEdited(0, {u"unedited"_s});
        // It came edited already.
        QCOMPARE(states(), (QStringList{u"needed"_s, u"edited"_s}));
        info->setEdit({EditStatus::Pending, false, true});
        QCOMPARE(states(), (QStringList{u"needed"_s, u"edited"_s}));
        info->setEdit({EditStatus::Pending, false, false});
        QCOMPARE(states(), (QStringList{u"needed"_s, u"pending"_s}));
        info->setEdit({EditStatus::Failed, false, false});
        QCOMPARE(states(), (QStringList{u"needed"_s, u"failed"_s}));
        info->setEdit({EditStatus::Ready, false, true});
        QCOMPARE(states(), (QStringList{u"needed"_s, u"edited"_s}));

        badge->setZ(1);
        click(badge);
        QTRY_VERIFY(m_viewer->property("originalShown").toBool());
        click(badge);
        QTRY_VERIFY(!m_viewer->property("originalShown").toBool());
    }

    void triesTheNextPictureOfTheOriginal()
    {
        m_view->show({single(5)});
        openEdited(0, {u"untouched"_s, u"unedited"_s});
        press();
        QTRY_VERIFY(m_viewer->property("originalShown").toBool());
        QCOMPARE(note(), u"Without the edit"_s);
        press();
        openEdited(0, {u"untouched"_s});
        press();
        QTRY_COMPARE(note(), u"The original can’t be loaded right now."_s);
        QVERIFY(!m_viewer->property("originalShown").toBool());
    }

    void keepsThePhotoWhenTheStackShowsAsAnother()
    {
        m_view->show({single(5), burst(), single(20)});
        open(1);
        call("showMember", 2);
        auto changed = burst();
        changed.keyPhoto = 12;
        m_view->show({changed, single(20)});
        QCOMPARE(shown(), 12);
        QCOMPARE(m_viewer->property("index").toInt(), 0);
        changed.keyPhoto = 10;
        m_view->show({single(3), changed});
        QCOMPARE(shown(), 12);
        QCOMPARE(m_viewer->property("index").toInt(), 1);
    }

    void aPhotoTakenOutOfItsStackIsShownOnItsOwn()
    {
        m_view->show({burst(), single(20)});
        open(0);
        m_view->show({{{photo(10), photo(12)}, 12}, single(11), single(20)});
        QCOMPARE(shown(), 11);
        QCOMPARE(member(), -1);
        QCOMPARE(m_viewer->property("index").toInt(), 1);
    }

    void theStripShowsAndPicksThePhotos()
    {
        m_view->show({burst(), single(20)});
        open(0);
        auto *strip = m_root->property("strip").value<QQuickItem *>();
        QVERIFY(strip);
        const auto names = [strip] {
            QStringList found;
            for (QQuickItem *button : buttons(strip))
                found.append(accessibleName(button));
            return found;
        };
        QTRY_COMPARE(names(), (QStringList{u"1 of 3"_s, u"2 of 3, Key Photo"_s, u"3 of 3"_s}));
        auto *pin = strip->findChild<QQuickItem *>(u"makeKeyPhoto"_s);
        QVERIFY(pin);
        QVERIFY(!pin->isEnabled());

        QSignalSpy asked(strip, SIGNAL(keyPhotoChosen()));
        // A press in the timeline beneath would not reach the strip.
        strip->setZ(1);
        click(buttons(strip).at(2));
        QCOMPARE(shown(), 12);
        QVERIFY(pin->isEnabled());
        click(pin);
        QCOMPARE(asked.count(), 1);
        strip->setProperty("canChange", false);
        QVERIFY(!pin->isEnabled());
        strip->setProperty("canChange", true);
        QVERIFY(pin->isEnabled());

        auto changed = burst();
        changed.keyPhoto = 12;
        m_view->show({changed, single(20)});
        QTRY_VERIFY(!pin->isEnabled());
        QCOMPARE(names(), (QStringList{u"1 of 3"_s, u"2 of 3"_s, u"3 of 3, Key Photo"_s}));
    }

    void readsAStackOnlyWhereOneIsShown()
    {
        StackAssets stack;
        QSignalSpy keys(&stack, &StackAssets::keysChanged);
        m_view->show({burst(), {{photo(20, kFavorite), photo(21)}, 99}});
        stack.open(m_view.get(), 12);
        QCOMPARE(stack.keys(), (QList<qint64>{10, 11, 12}));
        QCOMPARE(stack.keyPhoto(), 1);
        QCOMPARE(keys.count(), 1);
        stack.open(m_view.get(), 10);
        QCOMPARE(keys.count(), 1);
        // The key photo is not shown here.
        stack.open(m_view.get(), 21);
        QCOMPARE(stack.keyPhoto(), -1);
        QVERIFY(stack.isFavorite(0));
        QVERIFY(!stack.isFavorite(1));
        stack.open(m_view.get(), 7);
        QCOMPARE(stack.count(), 0);
        stack.open(nullptr, 10);
        QCOMPARE(stack.count(), 0);
        QCOMPARE(keys.count(), 3);
        // Without a library there is nothing to ask what else belongs to them.
        QCOMPARE(m_view->withStacks({11, 20}), (QList<qint64>{11, 20}));
    }

private:
    static View::Pile single(qint64 key)
    {
        return {{photo(key)}, -1};
    }

    static View::Pile burst()
    {
        return {{photo(10), photo(11), photo(12)}, 11};
    }

    void open(int index) const
    {
        call("show", index);
    }

    void call(const char *function, int argument) const
    {
        QVERIFY(QMetaObject::invokeMethod(m_viewer, function, Q_ARG(QVariant, argument)));
    }

    // Opens a photo as one whose original is in these sizes.
    void openEdited(int index, const QStringList &sizes, const QMatrix4x4 &map = {}) const
    {
        m_viewer->setProperty("onElea", true);
        open(index);
        original()->setProperty("known", QVariantMap{{u"sizes"_s, sizes}, {u"isOriginal"_s, true}, {u"map"_s, map}});
    }

    QObject *original() const
    {
        return m_viewer->property("original").value<QObject *>();
    }

    QObject *peek() const
    {
        return original()->property("peek").value<QObject *>();
    }

    // A tap. Under load it may last as long as holding, which leaves the original hidden; then it takes another one.
    void press() const
    {
        const auto on = [this] { return peek()->property("on").toBool(); };
        const bool wasOn = on();
        QElapsedTimer tap;
        do {
            tap.start();
            QVERIFY(QMetaObject::invokeMethod(peek(), "press"));
            QVERIFY(QMetaObject::invokeMethod(peek(), "release"));
        } while (!wasOn && !on() && tap.elapsed() >= peek()->property("holdTime").toInt());
    }

    QString note() const
    {
        return original()->property("note").toString();
    }

    qint64 shown() const
    {
        return m_viewer->property("key").toString().toLongLong();
    }

    int member() const
    {
        return m_viewer->property("member").toInt();
    }

    static QString accessibleName(QQuickItem *item)
    {
        const QObject *attached = item->findChild<QObject *>(QString(), Qt::FindDirectChildrenOnly);
        for (const QObject *child : item->children()) {
            if (child->inherits("QQuickAccessibleAttached"))
                attached = child;
        }
        return attached ? attached->property("name").toString() : QString();
    }

    // The pictures in the strip, from left to right.
    static QList<QQuickItem *> buttons(QQuickItem *strip)
    {
        QList<QQuickItem *> found;
        const std::function<void(QQuickItem *)> collect = [&](QQuickItem *item) {
            for (QQuickItem *child : item->childItems()) {
                if (child->inherits("QQuickAbstractButton") && child->objectName().isEmpty())
                    found.append(child);
                else
                    collect(child);
            }
        };
        collect(strip);
        std::ranges::sort(found, {}, [](const QQuickItem *item) { return item->x(); });
        return found;
    }

    void click(QQuickItem *item) const
    {
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {},
                          item->mapToScene(QPointF(item->width() / 2, item->height() / 2)).toPoint());
    }

    const QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    Blank *m_pictures = nullptr; // the engine's
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<View> m_view;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
    QQuickItem *m_viewer = nullptr;
};

QTEST_MAIN(TestViewer)
#include "tst_viewer.moc"
