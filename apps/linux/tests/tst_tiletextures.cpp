#include "assets.h"
#include "timelineitem.h"

#include <QQuickWindow>
#include <QSGRendererInterface>
#include <QTest>

#include <atomic>

using namespace Qt::StringLiterals;

namespace {

constexpr int kPhotos = 24;

// Photos of which each version has a thumbnail in another colour.
class Photos : public Assets
{
public:
    void show(quint32 version)
    {
        m_version = version;
        rust::Vec<elea::bridge::AssetRow> rows;
        for (int i = 0; i < kPhotos; ++i)
            rows.push_back({i + 1, 1'797'681'600 - i, 1'797'681'600 - i, 1.0F, 0x808080, 0, 0, version, 0});
        setRows(rows);
    }

    ThumbnailLoader *loader() const override { return &m_thumbnails; }

private:
    std::atomic<quint32> m_version = 0;
    mutable ThumbnailLoader m_thumbnails{
        [this](qint64, ThumbnailSize, const ThumbnailLoader::Meanwhile &) {
            const quint32 version = m_version;
            // Every other one is too large for the atlas. Its texture is of another kind, which leaves the memory of
            // the one before to nobody, so that reading it again is noticed.
            QImage image(8, version % 2 == 0 ? 2048 : 32, QImage::Format_RGB32);
            image.fill(QColor::fromHsv(int(version * 40 % 360), 200, 200));
            return ThumbnailLoader::Decoded{image, {version}};
        },
        2};
};

} // namespace

class TestTileTextures : public QObject
{
    Q_OBJECT

private slots:
    void initTestCase()
    {
        // The renderer for graphics cards without one: the one in software knows no batches.
        QQuickWindow::setSceneGraphBackend(u"rhi"_s);
        QQuickWindow::setGraphicsApi(QSGRendererInterface::Null);
    }

    void newerThumbnailsReplaceThoseOfOtherTiles()
    {
        QQuickWindow window;
        window.resize(1200, 800);
        Photos photos;
        TimelineItem timeline(window.contentItem());
        timeline.setSize(window.size());
        timeline.setZoomLevel(4);
        timeline.setAssets(&photos);
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));
        for (quint32 version = 1; version <= 10; ++version) {
            photos.show(version);
            const quint64 decoded = photos.loader()->decodedCount();
            // Asks for the thumbnails; the next frame has them all at once.
            window.grabWindow();
            QCOMPARE(window.rendererInterface()->graphicsApi(), QSGRendererInterface::Null);
            QTRY_VERIFY(photos.loader()->decodedCount() >= decoded + kPhotos);
            timeline.update();
            window.grabWindow();
        }
    }
};

QTEST_MAIN(TestTileTextures)
#include "tst_tiletextures.moc"
