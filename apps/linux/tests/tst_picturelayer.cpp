#include "picturelayer.h"

#include <QQuickWindow>
#include <QTest>

#include <algorithm>
#include <cstdlib>
#include <memory>

using namespace Qt::StringLiterals;

namespace {

constexpr qint64 kTileBytes = 514 * 514 * 4;
constexpr QColor kGround(0, 0, 255);

// Each place of it has a colour of its own, without any blue.
QImage places(int width, int height)
{
    QImage image(width, height, QImage::Format_RGBX8888);
    for (int y = 0; y < height; ++y) {
        auto *line = reinterpret_cast<QRgb *>(image.scanLine(y));
        for (int x = 0; x < width; ++x) {
            const int red = x * 255 / (width - 1);
            const int green = y * 255 / (height - 1);
            line[x] = qRgba(0, green, red, 255); // the bytes lie the other way round
        }
    }
    return image;
}

QImage plain(QSize size, const QColor &color)
{
    QImage image(size, QImage::Format_RGBX8888);
    image.fill(color);
    return image;
}

} // namespace

class TestPictureLayer : public QObject
{
    Q_OBJECT

private slots:
    void initTestCase()
    {
        // Draws the same everywhere.
        QQuickWindow::setSceneGraphBackend(u"software"_s);
    }

    void init()
    {
        m_window = std::make_unique<QQuickWindow>();
        m_window->setColor(kGround);
        m_window->resize(800, 600);
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
        m_uploads = TileUploads::of(m_window.get());
        m_mostInFrame = 0;
        connect(m_window.get(), &QQuickWindow::afterSynchronizing, this,
                [this] { m_mostInFrame = std::max(m_mostInFrame, m_uploads->inFrame()); }, Qt::DirectConnection);
    }

    void cleanup()
    {
        m_window.reset();
        QCOMPARE(m_uploads->held(), 0);
    }

    void showsEveryPlaceWhereItIs_data()
    {
        QTest::addColumn<bool>("scalable");
        QTest::addColumn<qreal>("zoom");
        QTest::addColumn<QPointF>("corner");
        QTest::newRow("whole") << true << 1.0 << QPointF(0, 0);
        QTest::newRow("between two sizes") << true << 1.7 << QPointF(-300, -200);
        QTest::newRow("its own pixels") << true << 4.0 << QPointF(-1700, -900);
        QTest::newRow("enlarged") << true << 9.0 << QPointF(-6400, -4800);
        QTest::newRow("small") << true << 0.2 << QPointF(100, 100);
        QTest::newRow("in one size only") << false << 1.7 << QPointF(-300, -200);
    }

    void showsEveryPlaceWhereItIs()
    {
        QFETCH(const bool, scalable);
        QFETCH(const qreal, zoom);
        QFETCH(const QPointF, corner);
        FullPicture picture;
        picture.setScalable(scalable);
        picture.setImage(places(3200, 2400));
        PictureLayer *layer = add(&picture);
        place(layer, zoom, corner);
        const QImage shown = settled();
        const QRectF rect(corner, QSizeF(800, 600) * zoom);
        for (int y = 3; y < 600; y += 23) {
            for (int x = 3; x < 800; x += 29) {
                const QColor color = shown.pixelColor(x, y);
                if (!rect.adjusted(2, 2, -2, -2).contains(x, y)) {
                    if (!rect.adjusted(-2, -2, 2, 2).contains(x, y))
                        QCOMPARE(color, kGround);
                    continue;
                }
                const int red = int((x + 0.5 - rect.x()) / rect.width() * 255);
                const int green = int((y + 0.5 - rect.y()) / rect.height() * 255);
                QVERIFY2(std::abs(color.red() - red) <= 3 && std::abs(color.green() - green) <= 3 && color.blue() <= 3,
                         qPrintable(u"%1,%2 is %3"_s.arg(x).arg(y).arg(color.name())));
            }
        }
    }

    void bringsFewTilesWithEachFrameWhateverTheNumberOfPictures()
    {
        FullPicture picture;
        picture.setScalable(true);
        picture.setImage(places(4000, 3000));
        for (int i = 0; i < 4; ++i)
            place(add(&picture), 5, {-1600, -1200});
        settled();
        QVERIFY(m_uploads->tiles() > 2 * TileUploads::kPerFrame);
        QCOMPARE(m_mostInFrame, TileUploads::kPerFrame);
    }

    void takesNoMoreThanTheScreenCanShow()
    {
        FullPicture picture;
        picture.setScalable(true);
        picture.setImage(places(6400, 4800));
        PictureLayer *layer = add(&picture);
        settled();
        // 800 by 600, where all of its pixels take 123 megabytes.
        QCOMPARE(m_uploads->tiles(), 4);
        QVERIFY(m_uploads->held() < 800 * 600 * 5);

        place(layer, 8, {-2800, -2100});
        settled();
        QVERIFY(m_uploads->held() < 20 * kTileBytes);
        const qint64 held = m_uploads->held();
        // All the way through it.
        for (int x = 0; x >= -5600; x -= 200) {
            place(layer, 8, {qreal(x), -2100});
            settled();
        }
        QVERIFY(m_uploads->mostHeld() < 2 * held);
        place(layer, 1, {});
        settled();
        QVERIFY(m_uploads->held() < 800 * 600 * 5);
    }

    void neverTakesMoreThanItsBudget_data()
    {
        QTest::addColumn<qint64>("budget");
        QTest::addColumn<bool>("isWhole");
        QTest::newRow("less sharp") << 8 * kTileBytes << true;
        QTest::newRow("the smallest") << 2 * kTileBytes << false;
        QTest::newRow("nothing") << qint64(0) << false;
    }

    void neverTakesMoreThanItsBudget()
    {
        QFETCH(const qint64, budget);
        QFETCH(const bool, isWhole);
        FullPicture picture;
        picture.setScalable(true);
        picture.setImage(places(6400, 4800));
        PictureLayer *layer = add(&picture);
        layer->setBudget(budget);
        for (const qreal zoom : {1.0, 2.0, 3.0, 5.0, 8.0, 4.0, 1.5}) {
            for (const qreal part : {0.0, 0.5, 1.0}) {
                place(layer, zoom, {-(zoom - 1) * 800 * part, -(zoom - 1) * 600 * part});
                const QImage shown = settled();
                if (isWhole)
                    QVERIFY(!hasGround(shown));
            }
        }
        QVERIFY(m_uploads->mostHeld() <= budget);
    }

    void keepsThePictureOfBeforeUntilTheNewOneIsThere()
    {
        FullPicture picture;
        picture.setScalable(true);
        picture.setImage(plain({2048, 1536}, Qt::red));
        PictureLayer *layer = add(&picture);
        place(layer, 6, {-2000, -1500});
        settled();
        picture.setImage(plain({6400, 4800}, Qt::green));
        for (int frame = 0; frame < 20; ++frame)
            QVERIFY(!hasGround(m_window->grabWindow()));
        QCOMPARE(m_window->grabWindow().pixelColor(400, 300), QColor(Qt::green));
        // Of the one before nothing is left.
        const qint64 held = m_uploads->held();
        layer->setPicture(nullptr);
        settled();
        QCOMPARE(m_uploads->held(), 0);
        layer->setPicture(&picture);
        settled();
        QCOMPARE(m_uploads->held(), held);
    }

    void zoomingNeverLeavesAGap()
    {
        FullPicture picture;
        picture.setScalable(true);
        picture.setImage(places(6400, 4800));
        PictureLayer *layer = add(&picture);
        settled();
        for (qreal zoom = 1; zoom < 12; zoom *= 1.2) {
            place(layer, zoom, {-(zoom - 1) * 500, -(zoom - 1) * 200});
            QVERIFY(!hasGround(m_window->grabWindow()));
        }
        for (qreal zoom = 12; zoom > 1; zoom /= 1.2) {
            place(layer, zoom, {-(zoom - 1) * 500, -(zoom - 1) * 200});
            QVERIFY(!hasGround(m_window->grabWindow()));
        }
    }

    void letsGoWithItsLayer()
    {
        FullPicture picture;
        picture.setImage(places(900, 700));
        PictureLayer *layer = add(&picture);
        settled();
        QVERIFY(m_uploads->held() > 0);
        delete layer;
        m_window->grabWindow();
        QCOMPARE(m_uploads->held(), 0);
    }

private:
    PictureLayer *add(FullPicture *picture)
    {
        auto *layer = new PictureLayer(m_window->contentItem());
        layer->setPicture(picture);
        place(layer, 1, {});
        return layer;
    }

    static void place(PictureLayer *layer, qreal zoom, QPointF corner)
    {
        layer->setPosition(corner);
        layer->setSize(QSizeF(800, 600) * zoom);
        layer->setSeen(QRectF(-corner, QSizeF(800, 600)));
    }

    // Once no frame brings anything more.
    QImage settled()
    {
        QImage shown;
        qint64 before = -1;
        while (std::exchange(before, m_uploads->tiles()) != m_uploads->tiles() || m_uploads->inFrame() > 0)
            shown = m_window->grabWindow();
        return shown.isNull() ? m_window->grabWindow() : shown;
    }

    static bool hasGround(const QImage &shown)
    {
        for (int y = 0; y < shown.height(); y += 7) {
            for (int x = 0; x < shown.width(); x += 7) {
                if (shown.pixelColor(x, y).blue() > 100)
                    return true;
            }
        }
        return false;
    }

    std::unique_ptr<QQuickWindow> m_window;
    std::shared_ptr<TileUploads> m_uploads;
    int m_mostInFrame = 0;
};

QTEST_MAIN(TestPictureLayer)
#include "tst_picturelayer.moc"
