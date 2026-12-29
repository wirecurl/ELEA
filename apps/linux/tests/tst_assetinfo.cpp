#include "assetinfo.h"

#include <QScopeGuard>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

#include <array>
#include <cstddef>
#include <memory>

using namespace Qt::StringLiterals;

namespace {

rust::String text(const char *value)
{
    return rust::String(value);
}

elea::bridge::DetailsResult found(elea::bridge::Details details)
{
    return {elea::bridge::ErrorKind::None, {}, std::move(details)};
}

elea::bridge::Details photo()
{
    elea::bridge::Details details;
    details.file_name = text("IMG_0042.heic");
    details.width = 4032;
    details.height = 3024;
    details.file_size = 2'437'120;
    details.camera_make = text("Apple");
    details.camera_model = text("iPhone 15 Pro");
    details.lens_model = text("iPhone 15 Pro back triple camera 6.86mm f/1.78");
    details.f_number = 1.78;
    details.exposure_time = text("1/120");
    details.iso = 80;
    details.focal_length = 6.86;
    details.city = text("Esslingen am Neckar");
    details.state = text("Baden-Württemberg");
    details.country = text("Germany");
    details.has_location = true;
    details.latitude = 48.74;
    details.longitude = -9.3075;
    details.people.push_back({text("2f1c"), text("Ada")});
    details.people.push_back({text("9e7b"), text("")});
    return details;
}

} // namespace

class TestAssetInfo : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        QLocale::setDefault(QLocale(QLocale::English, QLocale::UnitedKingdom));
    }

    // Memory that held something else must not show through as an edit nobody made.
    void knowsNothingBeforeItHasAPhoto()
    {
        alignas(AssetInfo) std::array<std::byte, sizeof(AssetInfo)> used{};
        // Volatile, or the compiler drops what is written before an object begins.
        for (std::byte &byte : used)
            const_cast<volatile std::byte &>(byte) = std::byte{1};
        AssetInfo *info = std::construct_at(reinterpret_cast<AssetInfo *>(used.data()));
        const auto gone = qScopeGuard([info] { std::destroy_at(info); });
        QCOMPARE(info->edit(), AssetInfo::Edit::NoEdit);
        QVERIFY(!info->isEditShown() && !info->isEditedLater());
        QCOMPARE(info->dimensions(), QString());
        QCOMPARE(info->fileSize(), QString());
        QCOMPARE(info->location(), QString());
        QCOMPARE(info->coordinates(), QString());
        QCOMPARE(info->libraryName(), QString());
        QVERIFY(!info->contents().isValid());
    }

    void tellsHowAnEditStands()
    {
        AssetInfo info;
        QCOMPARE(info.edit(), AssetInfo::Edit::NoEdit);
        QSignalSpy changed(&info, &AssetInfo::changed);
        info.setEdit({elea::bridge::EditStatus::Pending, false, true});
        QCOMPARE(changed.count(), 1);
        QCOMPARE(info.edit(), AssetInfo::Edit::Pending);
        QVERIFY(info.isEditShown() && !info.isEditedLater());
        info.setEdit({elea::bridge::EditStatus::Ready, true, true});
        QCOMPARE(info.edit(), AssetInfo::Edit::Drawn);
        QVERIFY(info.isEditedLater());
        info.setEdit({elea::bridge::EditStatus::Failed, false, false});
        QCOMPARE(info.edit(), AssetInfo::Edit::NotDrawn);
        QVERIFY(!info.isEditShown());
    }

    void tellsWhichPartOfAVideoShows()
    {
        using elea::bridge::TrimState;
        QLocale::setDefault(QLocale::c());
        AssetInfo info;
        QCOMPARE(info.trim() + info.trimNote(), QString());
        info.setTrimming({10'000, TrimState::None, 0, 0, 0});
        QCOMPARE(info.trim() + info.trimNote(), QString());
        info.setTrimming({10'000, TrimState::Pending, 2000, 5500, 0});
        QVERIFY(info.trim().startsWith(u"0:02.0 – 0:05.5 of 0:10.0"_s));
        QVERIFY(info.trimNote().contains(u"still"_s));
        info.setTrimming({10'000, TrimState::Failed, 2000, 5500, 0});
        QVERIFY(info.trimNote().contains(u"retry"_s));
        info.setTrimming({10'000, TrimState::Ready, 2000, 5500, 99});
        QCOMPARE(info.trimNote(), QString());
        info.setTrimming({10'000, TrimState::Ready, 2000, 5500, 1260});
        QVERIFY(info.trimNote().contains(u"1.3 s"_s));
    }

    void tellsWhatAPhotoWasRecognisedAs()
    {
        AssetInfo info;
        QVERIFY(!info.contents().isValid());
        elea::bridge::PhotoContents contents{true, {}};
        info.setContents(contents);
        QCOMPARE(info.contents(), QVariant(QVariantList()));
        contents.all.push_back(elea::bridge::PhotoContent::Receipt);
        contents.all.push_back(elea::bridge::PhotoContent::Handwriting);
        info.setContents(contents);
        QCOMPARE(info.contents(), QVariant(QVariantList{int(PhotoLibrary::Content::Receipt), int(PhotoLibrary::Content::Handwriting)}));
        info.setContents({false, {}});
        QVERIFY(!info.contents().isValid());
    }

    void tellsTheStarsAndKeywords()
    {
        AssetInfo info;
        QVERIFY(!info.labels().isValid());
        info.setLabels({true, 0, {}});
        QCOMPARE(info.labels().toMap(), (QVariantMap{{u"stars"_s, 0}, {u"keywords"_s, QStringList()}}));
        elea::bridge::PhotoLabels labels{true, 4, {}};
        labels.keywords.push_back(text("Käse"));
        labels.keywords.push_back(text("Strand"));
        info.setLabels(labels);
        QCOMPARE(info.labels().toMap(), (QVariantMap{{u"stars"_s, 4}, {u"keywords"_s, QStringList{u"Käse"_s, u"Strand"_s}}}));
        info.setKey(7);
        QVERIFY2(!info.labels().isValid(), "another photo");
    }

    void formatsWhatTheServerKnows()
    {
        AssetInfo info;
        QSignalSpy changed(&info, &AssetInfo::changed);
        info.setResult(found(photo()));
        QCOMPARE(changed.count(), 1);
        QCOMPARE(info.status(), AssetInfo::Status::Ready);
        QCOMPARE(info.fileName(), u"IMG_0042.heic"_s);
        QCOMPARE(info.format(), u"HEIC"_s);
        QCOMPARE(info.dimensions(), u"4032 × 3024"_s);
        QCOMPARE(info.megapixels(), u"12 MP"_s);
        QCOMPARE(info.fileSize(), u"2.4 MB"_s);
        QCOMPARE(info.camera(), u"Apple iPhone 15 Pro"_s);
        QCOMPARE(info.aperture(), u"ƒ/1.78"_s);
        QCOMPARE(info.exposure(), u"1/120 s"_s);
        QCOMPARE(info.iso(), u"ISO 80"_s);
        QCOMPARE(info.focalLength(), u"6.86 mm"_s);
        QCOMPARE(info.location(), u"Esslingen am Neckar, Baden-Württemberg, Germany"_s);
        QCOMPARE(info.coordinates(), u"48.7400° N, 9.3075° W"_s);
        QCOMPARE(info.mapUrl(),
                 QUrl(u"https://www.openstreetmap.org/?mlat=48.740000&mlon=-9.307500#map=15/48.740000/-9.307500"_s));
    }

    void tellsOnlyWhatAnAlbumSaysOfWhatOthersShow()
    {
        AssetInfo info;
        info.setAlbumEntry({true, true, text("Ben %1"), true, 1'714'572'300, 4000, 3000});
        QCOMPARE(info.status(), AssetInfo::Status::None);
        QVERIFY(info.isAlbumOnly() && !info.isUndated());
        QCOMPARE(info.addedToAlbum(), u"Added by Ben %1"_s);
        QCOMPARE(info.dimensions(), u"4000 × 3000"_s);
        QCOMPARE(info.megapixels(), u"12 MP"_s);
        info.setAlbumEntry({true, true, text(""), false, 0, 0, 0});
        QVERIFY(info.isUndated());
        QCOMPARE(info.addedToAlbum(), QString());
        QCOMPARE(info.dimensions(), QString());
        QCOMPARE(info.megapixels(), QString());
    }

    void tellsWhoAddedWhatIsInALibraryAsWell()
    {
        AssetInfo info;
        info.setResult(found(photo()));
        info.setAlbumEntry({true, false, text("Ben"), false, 0, 1, 1});
        QCOMPARE(info.status(), AssetInfo::Status::Ready);
        QVERIFY(!info.isAlbumOnly() && !info.isUndated());
        QCOMPARE(info.addedToAlbum(), u"Added by Ben"_s);
        QCOMPARE(info.dimensions(), u"4032 × 3024"_s);
    }

    void listsOnlyNamedPeople()
    {
        AssetInfo info;
        info.setResult(found(photo()));
        const QVariantList people = info.people();
        QCOMPARE(people.size(), 1);
        QCOMPARE(people[0].toMap()[u"name"_s].toString(), u"Ada"_s);
        QCOMPARE(people[0].toMap()[u"id"_s].toString(), u"2f1c"_s);
    }

    void listsTheFacesWithTheNamedAndSuggestedOnesFirst()
    {
        AssetInfo info;
        const auto face = [](const char *id, const char *person, const char *name) {
            return elea::bridge::Face{text(id), text(person), text(name), {0.25, 0.5, 0.1, 0.2}, false};
        };
        const auto shown = [&info] {
            QStringList faces;
            for (const QVariant &entry : info.faces()) {
                const QVariantMap map = entry.toMap();
                faces.append(QStringList{map[u"id"_s].toString(), map[u"person"_s].toString(), map[u"name"_s].toString(),
                                         map[u"suggested"_s].toString(), map[u"suggestedName"_s].toString()}
                                 .join(u'/'));
            }
            return faces;
        };
        rust::Vec<elea::bridge::Face> faces;
        faces.push_back(face("f1", "", ""));
        faces.push_back(face("f2", "group", ""));
        faces.push_back(face("f3", "ada", "Ada"));
        info.setFaces({text(""), true, faces});
        QCOMPARE(shown(), QStringList({u"f3/ada/Ada//"_s, u"f1////"_s, u"f2/group///"_s}));

        // The server is not sure about two, one of whom the user named meanwhile.
        elea::bridge::DetailsResult result{};
        result.details.suggestions.push_back({text("f2"), text("bea"), text("Bea")});
        result.details.suggestions.push_back({text("f3"), text("bea"), text("Bea")});
        info.setResult(result);
        QCOMPARE(shown(), QStringList({u"f2/group//bea/Bea"_s, u"f3/ada/Ada//"_s, u"f1////"_s}));
        QVERIFY(info.people().isEmpty());
    }

    void listsTheFacesInThePictureShown()
    {
        AssetInfo info;
        QSignalSpy faces(&info, &AssetInfo::facesChanged);
        QSignalSpy geometry(&info, &AssetInfo::geometryChanged);
        const auto show = [&info](const char *picture, bool hasMoved) {
            elea::bridge::PhotoFaces found{text(picture), true, {}};
            // A crop left nothing of the first two.
            found.faces.push_back({text("cut"), text("bea"), text("Bea"), {0.0, 0.2, 0.0, 0.3}, false});
            found.faces.push_back({text("lost"), text(""), text(""), {0.0, 0.2, 0.0, 0.3}, false});
            found.faces.push_back({text("found"), text(""), text(""), {hasMoved ? 0.6 : 0.5, 0.25, 0.25, 0.5}, false});
            found.faces.push_back({text("here"), text("ada"), text("Ada"), {0.5, 0.25, 0.25, 0.5}, true});
            info.setFaces(found);
        };
        const auto each = [&info](const QString &key) {
            QVariantList values;
            for (const QVariant &face : info.faces())
                values.append(face.toMap()[key]);
            return values;
        };
        show("", false);
        QCOMPARE(each(u"id"_s), (QVariantList{u"here"_s, u"found"_s, u"cut"_s}));
        QCOMPARE(each(u"cutAway"_s), (QVariantList{false, false, true}));
        QCOMPARE(each(u"drawn"_s), (QVariantList{true, false, false}));
        QCOMPARE(each(u"place"_s).at(1).toRectF(), QRectF(0.5, 0.25, 0.25, 0.5));
        QCOMPARE(info.geometry(), QString());
        QCOMPARE(faces.count(), 1);
        QCOMPARE(geometry.count(), 0);

        // Told again as after every change of the library.
        show("", false);
        QCOMPARE(faces.count(), 1);
        show("", true);
        QCOMPARE(faces.count(), 2);
        // The same places in another picture are other faces to look at.
        show("turned", true);
        QCOMPARE(faces.count(), 3);
        QCOMPARE(geometry.count(), 1);
        QCOMPARE(info.geometry(), u"turned"_s);

        elea::bridge::DetailsResult result{};
        result.details.drawn.push_back(text("found"));
        info.setResult(result);
        QCOMPARE(each(u"drawn"_s), (QVariantList{true, true, false}));
        QCOMPARE(faces.count(), 4);
    }

    void asksTheServerOnlyAboutPhotosItIsToTellOf()
    {
        QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        AssetInfo info;
        info.setLibrary(&library);
        info.setDetailed(false);
        info.setKey(7);
        QTest::qWait(400);
        QCOMPARE(info.status(), AssetInfo::Status::Loading);
        info.setDetailed(true);
        QTRY_COMPARE(info.status(), AssetInfo::Status::Failed);
    }

    void followsTheLocale()
    {
        QLocale::setDefault(QLocale(QLocale::German, QLocale::Germany));
        AssetInfo info;
        auto details = photo();
        details.exposure_time = text("0.5");
        details.width = 3000;
        details.height = 2000;
        info.setResult(found(std::move(details)));
        QCOMPARE(info.aperture(), u"ƒ/1,78"_s);
        QCOMPARE(info.exposure(), u"0,5 s"_s);
        QCOMPARE(info.megapixels(), u"6 MP"_s);
        QCOMPARE(info.dimensions(), u"3000 × 2000"_s);
        QCOMPARE(info.coordinates(), u"48,7400° N, 9,3075° W"_s);
    }

    void saysWhatTheFileSaysOfWhatWasCorrected()
    {
        AssetInfo info;
        auto details = photo();
        info.setResult(found(details));
        QCOMPARE(info.correctedTime(), QString());
        QCOMPARE(info.correctedLocation(), QString());

        details.time_corrected = true;
        details.location_corrected = true;
        info.setResult(found(details));
        QCOMPARE(info.correctedTime(), u"Corrected. The file has no capture time."_s);
        QCOMPARE(info.correctedLocation(), u"Corrected. The file has no location."_s);

        details.has_original_time = true;
        details.original_time = {1'714'572'300, 0, true, 7200};
        details.has_original_location = true;
        details.original_latitude = -33.9249;
        details.original_longitude = 18.4241;
        info.setResult(found(details));
        QCOMPARE(info.correctedTime(), u"Corrected. In the file: 1 May 2024, 14:05 · UTC+02:00"_s);
        QCOMPARE(info.correctedLocation(), u"Corrected. In the file: 33.9249° S, 18.4241° E"_s);
    }

    void namesTheCountryOfAnEleaPlaceInTheUsersLanguage()
    {
        AssetInfo info;
        auto details = photo();
        details.city = text("Zürich");
        details.state = text("Zurich");
        details.country = text("");
        details.country_code = text("CH");
        info.setResult(found(details));
        QCOMPARE(info.location(), u"Zürich, Zurich, Switzerland"_s);

        QLocale::setDefault(QLocale(QLocale::German, QLocale::Germany));
        info.setResult(found(details));
        QCOMPARE(info.location(), u"Zürich, Zurich, Schweiz"_s);
    }

    void namesTheCameraOnce()
    {
        AssetInfo info;
        auto details = photo();
        details.camera_make = text("NIKON CORPORATION");
        details.camera_model = text("NIKON Z 6_2");
        info.setResult(found(std::move(details)));
        QCOMPARE(info.camera(), u"NIKON Z 6_2"_s);

        details = photo();
        details.camera_model = text("");
        info.setResult(found(std::move(details)));
        QCOMPARE(info.camera(), u"Apple"_s);
    }

    void leavesUnknownValuesEmpty()
    {
        AssetInfo info;
        elea::bridge::Details details;
        details.file_name = text("scan");
        info.setResult(found(std::move(details)));
        QCOMPARE(info.status(), AssetInfo::Status::Ready);
        QCOMPARE(info.format(), QString());
        for (const QString &value : {info.dimensions(), info.megapixels(), info.fileSize(), info.camera(), info.lens(),
                                     info.aperture(), info.exposure(), info.iso(), info.focalLength(), info.location(),
                                     info.coordinates(), info.caption()})
            QVERIFY2(value.isEmpty(), qPrintable(value));
        QVERIFY(info.mapUrl().isEmpty());
        QVERIFY(info.people().isEmpty());
    }

    void reportsWhyItFailed()
    {
        AssetInfo info;
        info.setResult({elea::bridge::ErrorKind::Offline, text("connection refused"), {}});
        QCOMPARE(info.status(), AssetInfo::Status::Failed);
        QCOMPARE(info.problem(), PhotoLibrary::Problem::Offline);
        QVERIFY(info.fileName().isEmpty());
    }

    void withoutALibraryNothingIsFetched()
    {
        AssetInfo info;
        QSignalSpy keyChanged(&info, &AssetInfo::keyChanged);
        info.setKey(7);
        QCOMPARE(keyChanged.count(), 1);
        QCOMPARE(info.status(), AssetInfo::Status::None);
        info.setKey(7);
        QCOMPARE(keyChanged.count(), 1);
    }

    void aLibraryChangeFetchesAgainInPlace()
    {
        QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        AssetInfo info;
        info.setLibrary(&library);
        emit library.changed();
        QCOMPARE(info.status(), AssetInfo::Status::None);

        info.setKey(7);
        QCOMPARE(info.status(), AssetInfo::Status::Loading);
        // Signed out, the library has nothing to give.
        QTRY_COMPARE(info.status(), AssetInfo::Status::Failed);
        info.setResult(found(photo()));
        emit library.changed();
        QCOMPARE(info.status(), AssetInfo::Status::Ready);
        QCOMPARE(info.fileName(), u"IMG_0042.heic"_s);
        QTRY_COMPARE(info.status(), AssetInfo::Status::Failed);
    }

    void namesTheLibraryAndWhoAddedTheAsset()
    {
        AssetInfo info;
        QCOMPARE(info.libraryName(), QString());

        info.setOrigin({true, false, text(""), text("")});
        QCOMPARE(info.libraryName(), u"Personal library"_s);
        QCOMPARE(info.contributor(), QString());

        info.setOrigin({true, true, text("Family"), text("Ada")});
        QCOMPARE(info.libraryName(), u"Family"_s);
        QCOMPARE(info.contributor(), u"Added by Ada"_s);

        info.setOrigin({true, true, text(""), text("")});
        QCOMPARE(info.libraryName(), u"Shared library"_s);
        QCOMPARE(info.contributor(), QString());

        // An asset of an Immich server.
        info.setOrigin({false, false, text(""), text("")});
        QCOMPARE(info.libraryName(), QString());
        QCOMPARE(info.contributor(), QString());
    }
};

QTEST_GUILESS_MAIN(TestAssetInfo)
#include "tst_assetinfo.moc"
