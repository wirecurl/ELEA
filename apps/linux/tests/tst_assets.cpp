#include "assets.h"
#include "photoquery.h"

#include <QJSEngine>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;

namespace {

// Seconds since 1970 for a wall-clock time, read as UTC like the library stores it.
qint64 at(int year, int month, int day, int hour = 12, int minute = 0)
{
    return QDateTime(QDate(year, month, day), QTime(hour, minute), QTimeZone::UTC).toSecsSinceEpoch();
}

elea::bridge::AssetRow row(qint64 key, qint64 localTime, quint32 flags = 0, quint32 durationMs = 0,
                           quint32 version = 0)
{
    return {key, localTime, localTime, 1.5F, 0x336699, flags, durationMs, version, 0};
}

rust::Vec<elea::bridge::AssetRow> rows(std::initializer_list<elea::bridge::AssetRow> list)
{
    rust::Vec<elea::bridge::AssetRow> result;
    for (const auto &item : list)
        result.push_back(item);
    return result;
}

} // namespace

class TestAssets : public QObject
{
    Q_OBJECT

private slots:
    void initTestCase()
    {
        QLocale::setDefault(QLocale(QLocale::English, QLocale::UnitedKingdom));
    }

    void groupsByLocalDate()
    {
        Assets assets;
        // Late in the evening stays on its day, whatever the time zone of this computer.
        assets.setRows(rows({row(1, at(2026, 12, 19, 23, 50)), row(2, at(2026, 12, 19, 0, 10)),
                             row(3, at(2026, 11, 30)), row(4, at(2025, 1, 1))}));
        QCOMPARE(assets.count(), 4);
        QCOMPARE(assets.dayKey(0), assets.dayKey(1));
        QVERIFY(assets.dayKey(1) != assets.dayKey(2));
        QCOMPARE(assets.monthKey(0), 2026 * 12 + 11);
        QCOMPARE(assets.monthKey(2), 2026 * 12 + 10);
        QCOMPARE(assets.monthKey(3), 2025 * 12);
    }

    void whatWasAddedOrEditedLastGoesByThat()
    {
        // Taken in summer, and added or edited at the end of one month and the beginning of the next.
        elea::bridge::AssetRow first = row(1, at(2025, 7, 1, 8));
        elea::bridge::AssetRow second = row(2, at(2025, 7, 3, 9));
        first.placed_time = at(2025, 12, 1, 0, 5);
        second.placed_time = at(2025, 11, 30, 23, 55);
        Assets assets;
        assets.setRows(rows({first, second}));
        QCOMPARE(assets.monthKey(0), 2025 * 12 + 11);
        QCOMPARE(assets.sectionSize(0, Assets::Span::Month), 1);
        QCOMPARE(assets.monthText(0), u"December 2025"_s);
        QCOMPARE(assets.dayText(1), u"30 November 2025"_s);
        QCOMPARE(assets.weekdayText(1), u"Sunday"_s);

        assets.setScope(Assets::Scope::Collection);
        assets.setScopeId(u"recentlyAdded"_s);
        assets.setRows(rows({first, second}));
        QCOMPARE(assets.monthText(1), u"Added in November 2025"_s);
        QCOMPARE(assets.dayText(0), u"1 December 2025"_s);
        assets.setScopeId(u"recentlyEdited"_s);
        assets.setRows(rows({first, second}));
        QCOMPARE(assets.monthText(0), u"Edited in December 2025"_s);
        QCOMPARE(assets.dayText(1), u"30 November 2025"_s);
        // The photo itself still says when it was taken.
        QCOMPARE(assets.longDateText(0), u"Tuesday, 1 July 2025"_s);
        QCOMPARE(assets.timeText(0), u"08:00"_s);
        QCOMPARE(assets.dateText(0, Assets::Span::Month), u"July 2025"_s);
        assets.setScopeId(u"videos"_s);
        assets.setRows(rows({first, second}));
        QCOMPARE(assets.monthText(0), u"December 2025"_s);
        QCOMPARE(assets.monthText(2), QString());
        QCOMPARE(assets.dayText(-1), QString());
    }

    void sections()
    {
        Assets assets;
        assets.setRows(rows({row(1, at(2026, 12, 19)), row(2, at(2026, 12, 2)), row(3, at(2026, 11, 30)),
                             row(4, at(2025, 7, 1)), row(5, at(2025, 6, 1))}));
        QCOMPARE(assets.sectionStart(1, Assets::Span::Month), 0);
        QCOMPARE(assets.sectionSize(1, Assets::Span::Month), 2);
        QCOMPARE(assets.sectionStart(2, Assets::Span::Year), 0);
        QCOMPARE(assets.sectionSize(2, Assets::Span::Year), 3);
        QCOMPARE(assets.sectionSize(4, Assets::Span::Day), 1);
        QCOMPARE(assets.sectionStart(-1, Assets::Span::Day), -1);
        QCOMPARE(assets.sectionSize(5, Assets::Span::Day), 0);

        const QVariantList months = assets.sections(Assets::Span::Month);
        QCOMPARE(months.size(), 4);
        QCOMPARE(months[0].toMap().value(u"count"_s).toInt(), 2);
        QCOMPARE(months[1].toMap().value(u"index"_s).toInt(), 2);
        const QVariantList years = assets.sections(Assets::Span::Year);
        QCOMPARE(years.size(), 2);
        QCOMPARE(years[1].toMap().value(u"index"_s).toInt(), 3);
        QCOMPARE(Assets().sections(Assets::Span::Year).size(), 0);
    }

    void dates()
    {
        Assets assets;
        assets.setRows(rows({row(1, at(2026, 12, 19, 18, 5)), row(2, at(2026, 11, 25)), row(3, at(2025, 3, 1))}));
        QCOMPARE(assets.dateText(0, Assets::Span::Month), u"December 2026"_s);
        QCOMPARE(assets.dateText(0, Assets::Span::Year), u"2026"_s);
        QCOMPARE(assets.dateText(0, Assets::Span::Day), u"19 December 2026"_s);
        QCOMPARE(assets.weekdayText(0), u"Saturday"_s);
        QCOMPARE(assets.timeText(0), u"18:05"_s);
        QCOMPARE(assets.dateText(7, Assets::Span::Day), QString());
    }

    void germanDates()
    {
        QLocale::setDefault(QLocale(QLocale::German, QLocale::Germany));
        Assets assets;
        assets.setRows(rows({row(1, at(2026, 12, 19)), row(2, at(2026, 11, 25))}));
        QCOMPARE(assets.dateText(0, Assets::Span::Month), u"Dezember 2026"_s);
        QLocale::setDefault(QLocale(QLocale::English, QLocale::UnitedKingdom));
    }

    void videos()
    {
        Assets assets;
        assets.setRows(rows({row(1, at(2026, 1, 1), 2, 65'400), row(2, at(2026, 1, 1), 2 | 1, 3'723'000),
                             row(3, at(2026, 1, 1), 4)}));
        QCOMPARE(assets.videoCount(), 2);
        QVERIFY(assets.isVideo(0));
        QVERIFY(assets.isFavorite(1));
        QVERIFY(!assets.isFavorite(0));
        QVERIFY(assets.isLivePhoto(2));
        QCOMPARE(assets.durationText(0), u"1:05"_s);
        QCOMPARE(assets.durationText(1), u"1:02:03"_s);
        QCOMPARE(assets.durationText(2), QString());
    }

    void coversArePhotosFavouritesFirst()
    {
        constexpr quint32 favorite = 1;
        constexpr quint32 video = 2;
        Assets assets;
        assets.setRows(rows({row(1, at(2026, 12, 19), video), row(2, at(2026, 12, 18)), row(3, at(2026, 12, 17), video),
                             row(4, at(2026, 12, 16), video | favorite), row(5, at(2026, 12, 15)),
                             row(6, at(2026, 11, 30), video), row(7, at(2026, 11, 29), video)}));
        // The middle of December is a video, so its nearest photo stands in; favourite videos do not count.
        QCOMPARE(assets.coverIndex(4, Assets::Span::Month), 1);
        QCOMPARE(assets.coverIndex(5, Assets::Span::Month), 6);
        QCOMPARE(assets.coverIndex(0, Assets::Span::Year), 4);
        QCOMPARE(assets.coverIndex(7, Assets::Span::Year), -1);

        assets.setRows(rows({row(1, at(2026, 12, 19)), row(2, at(2026, 12, 18)), row(3, at(2026, 12, 17), favorite)}));
        QCOMPARE(assets.coverIndex(0, Assets::Span::Month), 2);
    }

    void keysSurviveReloads()
    {
        Assets assets;
        QSignalSpy reset(&assets, &Assets::reset);
        assets.setRows(rows({row(10, at(2026, 1, 2)), row(20, at(2026, 1, 1))}));
        QCOMPARE(assets.indexOfKey(20), 1);
        assets.setRows(rows({row(30, at(2026, 1, 3)), row(10, at(2026, 1, 2)), row(20, at(2026, 1, 1))}));
        QCOMPARE(reset.count(), 2);
        QCOMPARE(assets.indexOfKey(20), 2);
        QCOMPARE(assets.indexOfKey(99), -1);
        QCOMPARE(assets.assetKey(0), 30);
        QCOMPARE(assets.assetKey(3), -1);
    }

    void versionsFollowTheRows()
    {
        Assets assets;
        assets.setRows(rows({row(1, at(2026, 1, 2), 0, 0, 7), row(2, at(2026, 1, 1), 0, 0, 9)}));
        QCOMPARE(assets.version(0), 7U);
        QCOMPARE(assets.version(1), 9U);
        QCOMPARE(assets.version(2), 0U);
        assets.setRows(rows({row(1, at(2026, 1, 2), 0, 0, 8), row(2, at(2026, 1, 1), 0, 0, 9)}));
        QCOMPARE(assets.version(0), 8U);
    }

    void withoutLibrary()
    {
        Assets assets;
        assets.setRows(rows({row(1, at(2026, 1, 1))}));
        QCOMPARE(assets.loader(), nullptr);
        QCOMPARE(assets.place(0), QString());
        QCOMPARE(assets.placesText(0, Assets::Span::Month), QString());
        QVERIFY(assets.placeholder(0).isNull());
        // Without a library there is nothing to read: reloading empties the list.
        assets.reload();
        QCOMPARE(assets.count(), 0);
    }

    void chronological()
    {
        Assets assets;
        QVERIFY(assets.chronological());
        assets.setScope(Assets::Scope::Collection);
        QVERIFY(assets.chronological());
        assets.setScope(Assets::Scope::Search);
        assets.setScopeId(u"beach"_s);
        QVERIFY2(!assets.chronological(), "the best match first");
        PhotoQuery query;
        query.setStars(3);
        assets.setScopeId(query.id());
        QVERIFY2(assets.chronological(), "there is no better match");
        assets.setScope(Assets::Scope::Notice);
        QVERIFY(assets.chronological());
    }

    void anAlbumIsChronologicalUnlessItGoesByWhatWasAdded()
    {
        Assets assets;
        assets.setScope(Assets::Scope::Album);
        QVERIFY(assets.chronological());
        QSignalSpy changed(&assets, &Assets::orderChanged);
        assets.setAlbumOrder(PhotoLibrary::AlbumOrder::Added);
        QCOMPARE(changed.count(), 1);
        QVERIFY(!assets.chronological());
        assets.setAlbumOrder(PhotoLibrary::AlbumOrder::Added);
        QCOMPARE(changed.count(), 1);
        assets.setAlbumOrder(PhotoLibrary::AlbumOrder::Newest);
        QVERIFY(assets.chronological());
        assets.setAlbumOrder(PhotoLibrary::AlbumOrder::Added);
        assets.setScope(Assets::Scope::Library);
        QVERIFY(assets.chronological());
    }

    void tellsWhatOthersShowInAnAlbum()
    {
        Assets assets;
        assets.setRows(rows({row(1, at(2026, 1, 1), 1 << 8 | 1 << 9), row(2, at(2026, 1, 1), 1 << 7),
                             row(3, at(2026, 1, 1), 1 << 7 | 1 << 8), row(4, at(2026, 1, 1), 1 << 7 | 1 << 9),
                             row(5, at(2026, 1, 1))}));
        QVERIFY(!assets.isAlbumOnly(0) && assets.isRemovable(0));
        QVERIFY(assets.isAlbumOnly(1) && !assets.isRemovable(1));
        QVERIFY(assets.isAlbumOnly(2) && assets.isRemovable(2));
        QVERIFY(!assets.isAlbumOnly(5) && !assets.isRemovable(-1));
        // What others added only where the album allows it; outside an album no row says anything about it.
        QVERIFY(assets.isSavable(0) && !assets.isSavable(1) && !assets.isSavable(2) && assets.isSavable(3));
        QVERIFY(assets.isSavable(4) && !assets.isSavable(5) && !assets.isSavable(-1));
    }

    void theKeysOfWhatOthersShowPassThroughScripts()
    {
        // Where the library begins to count them: neighbours must not become one as numbers of a script.
        constexpr qint64 first = qint64(1) << 52;
        Assets assets;
        assets.setRows(rows({row(first, at(2026, 1, 1)), row(first + 1, at(2026, 1, 2)), row(first + 2, at(2026, 1, 3))}));
        QJSEngine engine;
        engine.globalObject().setProperty(u"assets"_s, engine.newQObject(&assets));
        QJSEngine::setObjectOwnership(&assets, QJSEngine::CppOwnership);

        const QJSValue keys = engine.evaluate(uR"(
            const keys = [0, 1, 2].map(index => Number(String(assets.assetKey(index))))
            const again = assets.withStacks(keys)
            again.map(key => assets.indexOfKey(key)).concat(again)
        )"_s);
        QVERIFY2(!keys.isError(), qPrintable(keys.toString()));
        QCOMPARE(qjsvalue_cast<QList<qint64>>(keys), (QList<qint64>{0, 1, 2, first, first + 1, first + 2}));
    }

    void tellsHowReadingItsAlbumWent()
    {
        const QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        Assets assets;
        assets.setScope(Assets::Scope::Album);
        assets.setScopeId(u"a"_s);
        QSignalSpy read(&assets, &Assets::albumRead);
        assets.setLibrary(&library);
        // Nobody is signed in who could be asked for it.
        QTRY_COMPARE(read.count(), 1);
        QCOMPARE(read.first().first().value<PhotoLibrary::Problem>(), PhotoLibrary::Problem::Other);

        emit library.albumRead(u"b"_s, PhotoLibrary::Problem::Offline);
        QCOMPARE(read.count(), 1);
        emit library.albumRead(u"a"_s, PhotoLibrary::Problem::Offline);
        QCOMPARE(read.last().first().value<PhotoLibrary::Problem>(), PhotoLibrary::Problem::Offline);
        assets.setScopeId({});
        emit library.albumRead(u"a"_s, PhotoLibrary::Problem::None);
        QCOMPARE(read.count(), 2);
    }
};

QTEST_GUILESS_MAIN(TestAssets)
#include "tst_assets.moc"
