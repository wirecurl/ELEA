#include "fullpicture.h"

#include <QBuffer>
#include <QColorSpace>
#include <QImageWriter>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

#include <memory>
#include <utility>

using namespace Qt::StringLiterals;
using namespace std::chrono_literals;

namespace {

QImage halves(int width, int height)
{
    QImage image(width, height, QImage::Format_RGB32);
    image.fill(QColor(200, 40, 40));
    for (int y = 0; y < height; ++y) {
        for (int x = width / 2; x < width; ++x)
            image.setPixelColor(x, y, QColor(40, 40, 200));
    }
    return image;
}

QByteArray jpeg(const QImage &image, QImageIOHandler::Transformations turned = QImageIOHandler::TransformationNone)
{
    QByteArray file;
    QBuffer buffer(&file);
    buffer.open(QIODevice::WriteOnly);
    QImageWriter writer(&buffer, "jpeg");
    writer.setQuality(95);
    writer.setTransformation(turned);
    writer.write(image);
    return file;
}

} // namespace

class TestFullPicture : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        QVERIFY(m_directory.isValid());
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
    }

    void aFileIsShownAsItLies()
    {
        const QImage image = FullPicture::decoded(jpeg(halves(400, 200), QImageIOHandler::TransformationRotate90), 0);
        QCOMPARE(image.size(), QSize(200, 400));
        QCOMPARE(image.format(), QImage::Format_RGBX8888);
        QVERIFY(image.pixelColor(100, 50).red() > 150 && image.pixelColor(100, 350).blue() > 150);
    }

    void aLargerOneIsMadeSmaller()
    {
        const QByteArray file = jpeg(halves(400, 200));
        QCOMPARE(FullPicture::decoded(file, 80000).size(), QSize(400, 200));
        QCOMPARE(FullPicture::decoded(file, 20000).size(), QSize(200, 100));
        QVERIFY(FullPicture::decoded("no picture", 0).isNull());
        QVERIFY(FullPicture::decoded({}, 100).isNull());
    }

    void itsColoursAreThoseOfTheScreen()
    {
        QImage wide(40, 40, QImage::Format_RGB32);
        wide.fill(QColor(200, 100, 100));
        wide.setColorSpace(QColorSpace::DisplayP3);
        const QColor shown = FullPicture::decoded(jpeg(wide), 0).pixelColor(20, 20);
        QVERIFY2(shown.red() > 205 && shown.green() < 98, qPrintable(shown.name()));

        // To be drawn from it keeps its numbers, and one in sRGB gets those of the same colour.
        const auto drawnFrom = [](const QImage &image) {
            const QImage decoded = FullPicture::decoded(jpeg(image), 0, true);
            return std::pair(decoded.colorSpace(), decoded.pixelColor(20, 20));
        };
        const auto [space, kept] = drawnFrom(wide);
        QCOMPARE(space, QColorSpace(QColorSpace::DisplayP3));
        QVERIFY2(qAbs(kept.red() - 200) < 4 && qAbs(kept.green() - 100) < 4, qPrintable(kept.name()));
        wide.setColorSpace({});
        const auto [same, turned] = drawnFrom(wide);
        QCOMPARE(same, space);
        QVERIFY2(turned.red() < 195 && turned.green() > 101, qPrintable(turned.name()));
    }

    void aScalablePictureComesInSmallerSizesToo()
    {
        const auto sizes = [](const QList<QImage> &levels) {
            QList<QSize> sizes;
            for (const QImage &level : levels)
                sizes.append(level.size());
            return sizes;
        };
        FullPicture picture;
        picture.setImage(halves(1201, 5));
        QCOMPARE(sizes(picture.levels()), QList<QSize>({{1201, 5}}));
        picture.setScalable(true);
        QVERIFY(picture.levels().isEmpty());
        picture.setImage(halves(1201, 5));
        QCOMPARE(sizes(picture.levels()), QList<QSize>({{1201, 5}, {601, 3}, {301, 2}, {151, 1}}));
        for (const QImage &level : picture.levels()) {
            QCOMPARE(level.format(), QImage::Format_RGBX8888);
            QCOMPARE(level.pixelColor(0, 0), picture.image().pixelColor(0, 0));
        }
        picture.setImage(halves(200, 100));
        QCOMPARE(picture.levels().size(), 1);
    }

    void aServerIsAskedLessAndLessOften()
    {
        QCOMPARE(FullPicture::waitAfter(1), 500ms);
        QCOMPARE(FullPicture::waitAfter(2), 750ms);
        QCOMPARE(FullPicture::waitAfter(12), 10000ms);
        QVERIFY(!FullPicture::waitAfter(14));
    }

    void nothingIsLoadedUntilItIsWanted()
    {
        FullPicture picture;
        QSignalSpy changed(&picture, &FullPicture::changed);
        picture.setLibrary(m_library.get());
        QTest::qWait(20);
        QCOMPARE(picture.status(), FullPicture::Status::None);
        QCOMPARE(changed.size(), 0);

        // Nobody is signed in, so there is none.
        picture.setKey(7);
        QCOMPARE(picture.status(), FullPicture::Status::Loading);
        QTRY_COMPARE(picture.status(), FullPicture::Status::Failed);
        QVERIFY(picture.image().isNull());
        picture.setVersion(u"another"_s);
        QCOMPARE(picture.status(), FullPicture::Status::Loading);
        QTRY_COMPARE(picture.status(), FullPicture::Status::Failed);

        picture.setImage(halves(30, 20));
        QCOMPARE(picture.status(), FullPicture::Status::Ready);
        QCOMPARE(picture.image().size(), QSize(30, 20));
        picture.setKey(-1);
        QCOMPARE(picture.status(), FullPicture::Status::None);
        QVERIFY(picture.image().isNull());
    }

    void whatIsNotWantedAnyMoreIsNotShown()
    {
        FullPicture picture;
        picture.setLibrary(m_library.get());
        picture.setKey(7);
        QTest::qWait(1);
        picture.setImage(halves(30, 20));
        m_library->pictureWorker().waitForDone();
        QTest::qWait(20);
        QCOMPARE(picture.status(), FullPicture::Status::Ready);

        // It may be gone before the answer.
        auto gone = std::make_unique<FullPicture>();
        gone->setLibrary(m_library.get());
        gone->setKey(8);
        QTest::qWait(1);
        gone.reset();
        m_library->pictureWorker().waitForDone();
        QTest::qWait(20);
    }

private:
    QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
};

QTEST_MAIN(TestFullPicture)
#include "tst_fullpicture.moc"
