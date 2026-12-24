#include "thumbnailloader.h"

#include <QSignalSpy>
#include <QTest>

#include <latch>
#include <tuple>
#include <mutex>
#include <set>

namespace {

std::vector<std::pair<ThumbnailKey, ThumbnailLoader::Decoded>> collect(ThumbnailLoader &loader, size_t count)
{
    std::vector<std::pair<ThumbnailKey, ThumbnailLoader::Decoded>> all;
    // A timeout shows up as fewer images than expected.
    std::ignore = QTest::qWaitFor(
        [&] {
            for (auto &entry : loader.takeReady())
                all.push_back(std::move(entry));
            return all.size() >= count;
        },
        QDeadlineTimer(5000));
    return all;
}

} // namespace

class TestThumbnailLoader : public QObject
{
    Q_OBJECT

private slots:
    void keysCombineAssetAndSize()
    {
        for (const ThumbnailSize size : {ThumbnailSize::Small, ThumbnailSize::Regular, ThumbnailSize::Large}) {
            const ThumbnailKey key = thumbnailKey(123'456'789'012, size);
            QCOMPARE(thumbnailAsset(key), 123'456'789'012);
            QCOMPARE(thumbnailSize(key), size);
        }
    }

    void decodesWhatIsRequested()
    {
        ThumbnailLoader loader(
            [](qint64 asset, ThumbnailSize size, const ThumbnailLoader::Meanwhile &) {
                QImage image(int(asset), 1 + int(size), QImage::Format_RGBA8888);
                image.fill(Qt::red);
                return ThumbnailLoader::Decoded{image, quint32(asset) * 10};
            },
            2);
        QSignalSpy ready(&loader, &ThumbnailLoader::ready);
        loader.request({thumbnailKey(4, ThumbnailSize::Small), thumbnailKey(5, ThumbnailSize::Large)});
        const auto images = collect(loader, 2);
        QCOMPARE(images.size(), 2U);
        // Sent after the images are there, so they may be taken before it.
        QTRY_VERIFY(ready.count() >= 1);
        for (const auto &[key, decoded] : images) {
            QCOMPARE(decoded.image.width(), thumbnailAsset(key));
            QCOMPARE(decoded.image.height(), 1 + int(thumbnailSize(key)));
            // Converted once on the worker, so uploading needs no conversion.
            QCOMPARE(decoded.image.format(), QImage::Format_RGBX8888);
            QCOMPARE(decoded.shows.version, quint32(thumbnailAsset(key)) * 10);
        }
        QCOMPARE(loader.decodedCount(), 2U);
    }

    void whatStandsInComesFirst()
    {
        using State = ThumbnailLoader::State;
        std::latch seen(1);
        ThumbnailLoader loader(
            [&](qint64, ThumbnailSize, const ThumbnailLoader::Meanwhile &meanwhile) {
                meanwhile({QImage(1, 1, QImage::Format_RGBA8888), 7, State::Awaited});
                seen.wait();
                return ThumbnailLoader::Decoded{{}, 0, State::Missing};
            },
            1);
        const ThumbnailKey key = thumbnailKey(1, ThumbnailSize::Regular);
        loader.request({key});
        const auto first = collect(loader, 1);
        QCOMPARE(first.size(), 1U);
        QCOMPARE(first.front().second.shows.state, State::Awaited);
        QCOMPARE(first.front().second.image.format(), QImage::Format_RGBX8888);
        // It is still being asked for.
        loader.request({key});
        seen.count_down();
        const auto last = collect(loader, 1);
        QCOMPARE(last.size(), 1U);
        QCOMPARE(last.front().first, key);
        QCOMPARE(last.front().second.shows.state, State::Missing);
        QVERIFY(last.front().second.image.isNull());
        QTest::qWait(50);
        QCOMPARE(loader.takeReady().size(), 0U);
        QCOMPARE(loader.decodedCount(), 1U);
    }

    void onlyWhatHelpsIsAskedForAgain_data()
    {
        using State = ThumbnailLoader::State;
        QTest::addColumn<State>("state");
        QTest::addColumn<quint32>("version");
        QTest::addColumn<bool>("answers");
        QTest::newRow("the one asked for") << State::Final << 7U << true;
        QTest::newRow("one from before the photo changed") << State::Final << 6U << false;
        QTest::newRow("one that stands in for it") << State::Awaited << 7U << false;
        QTest::newRow("one that has to do for now") << State::Missing << 7U << true;
        QTest::newRow("one that had to do before the photo changed") << State::Missing << 6U << false;
        QTest::newRow("none at all") << State::Missing << 0U << true;
    }

    void onlyWhatHelpsIsAskedForAgain()
    {
        QFETCH(const ThumbnailLoader::State, state);
        QFETCH(const quint32, version);
        QTEST(ThumbnailLoader::Shows(version, state).answers(7), "answers");
    }

    void dropsRequestsNoLongerWanted()
    {
        std::latch started(1);
        std::latch release(1);
        std::mutex mutex;
        std::set<qint64> decoded;
        ThumbnailLoader loader(
            [&](qint64 asset, ThumbnailSize, const ThumbnailLoader::Meanwhile &) {
                if (asset == 1) {
                    started.count_down();
                    release.wait();
                }
                std::scoped_lock lock(mutex);
                decoded.insert(asset);
                return ThumbnailLoader::Decoded{QImage(1, 1, QImage::Format_RGBA8888), 0};
            },
            1);
        loader.request({thumbnailKey(1, ThumbnailSize::Small), thumbnailKey(2, ThumbnailSize::Small),
                        thumbnailKey(3, ThumbnailSize::Small)});
        started.wait();
        // Scrolled on while the first one decodes: 2 and 3 are not wanted any more.
        loader.request({thumbnailKey(4, ThumbnailSize::Small), thumbnailKey(1, ThumbnailSize::Small)});
        release.count_down();
        QCOMPARE(collect(loader, 2).size(), 2U);
        std::scoped_lock lock(mutex);
        QCOMPARE(decoded, (std::set<qint64>{1, 4}));
    }
};

QTEST_GUILESS_MAIN(TestThumbnailLoader)
#include "tst_thumbnailloader.moc"
