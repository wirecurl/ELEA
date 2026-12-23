#include "assetinfo.h"

#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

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

    void listsOnlyNamedPeople()
    {
        AssetInfo info;
        info.setResult(found(photo()));
        const QVariantList people = info.people();
        QCOMPARE(people.size(), 1);
        QCOMPARE(people[0].toMap()[u"name"_s].toString(), u"Ada"_s);
        QCOMPARE(people[0].toMap()[u"id"_s].toString(), u"2f1c"_s);
    }

    void namesWhoTheFacesShowWithoutTheServer()
    {
        AssetInfo info;
        const auto face = [](const char *id, const char *person, const char *name, bool hidden = false) {
            return elea::bridge::Face{text(id), text(person), text(name), hidden};
        };
        rust::Vec<elea::bridge::Face> faces;
        faces.push_back(face("f1", "ada", "Ada"));
        faces.push_back(face("f2", "", ""));
        faces.push_back(face("f3", "unnamed", ""));
        faces.push_back(face("f4", "carl", "Carl", true));
        // A mirror shows her twice.
        faces.push_back(face("f5", "ada", "Ada"));
        info.setFaces(faces);
        QCOMPARE(info.people(),
                 QVariantList({QVariantMap{{u"id"_s, u"ada"_s}, {u"name"_s, u"Ada"_s}, {u"face"_s, u"f1"_s}}}));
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
