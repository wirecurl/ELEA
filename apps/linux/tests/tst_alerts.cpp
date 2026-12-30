#include "alerts.h"

#include <QTest>

using namespace Qt::StringLiterals;
using elea::bridge::Alert;
using elea::bridge::AlertKind;
using elea::bridge::Disk;
using elea::bridge::Shortage;

class TestAlerts : public QObject
{
    Q_OBJECT

private slots:
    void saysWhatIsWrongAndWhereToLook_data()
    {
        QTest::addColumn<AlertKind>("kind");
        QTest::addColumn<Shortage>("shortage");
        QTest::addColumn<Disk>("disk");
        QTest::addColumn<QString>("title");
        QTest::addColumn<QString>("text");
        QTest::addColumn<QString>("page");
        const auto space = u"The server is running out of disk space"_s;
        const auto previews = u"The disk with the previews is filling up"_s;
        QTest::newRow("little space") << AlertKind::Space << Shortage::Low << Disk::Originals << space << u"Everything still works."_s << u"Storage"_s;
        QTest::newRow("previews wait") << AlertKind::Space << Shortage::DerivedWaits << Disk::Originals << space << u"Files are still taken"_s << u"Storage"_s;
        QTest::newRow("uploads wait") << AlertKind::Space << Shortage::Full << Disk::Originals << space << u"Uploads, phone backups"_s << u"Storage"_s;
        QTest::newRow("disk of the previews") << AlertKind::Space << Shortage::DerivedWaits << Disk::Previews << previews << u"Files are still taken"_s << u"Storage"_s;
        QTest::newRow("disk of the database") << AlertKind::Space << Shortage::Full << Disk::Database << u"The disk with the database is filling up"_s << u"Uploads, phone backups"_s << u"Storage"_s;
        QTest::newRow("originals away") << AlertKind::OriginalsAway << Shortage::Low << Disk::Originals << u"The originals are out of reach"_s << u"The server does not get to"_s << u"Storage"_s;
        QTest::newRow("snapshot failed") << AlertKind::SnapshotFailed << Shortage::Low << Disk::Originals << u"The nightly snapshot of the database failed"_s << u"Snapshots are"_s << u"Backups"_s;
        QTest::newRow("no snapshot") << AlertKind::SnapshotOverdue << Shortage::Low << Disk::Originals << u"No snapshot of the database for two days"_s << u"Snapshots are"_s << u"Backups"_s;
        QTest::newRow("damage") << AlertKind::Damage << Shortage::Low << Disk::Originals << u"12 original(s) are damaged or missing"_s << u"The integrity check"_s << u"Integrity"_s;
        QTest::newRow("silent device") << AlertKind::SilentDevice << Shortage::Low << Disk::Originals << u"Nothing heard from Anna's %1 phone since May 1, 2024"_s << u"It used to back up"_s << u"Account"_s;
    }

    void saysWhatIsWrongAndWhereToLook()
    {
        QFETCH(const AlertKind, kind);
        QFETCH(const Shortage, shortage);
        QFETCH(const Disk, disk);
        QFETCH(const QString, title);
        QFETCH(const QString, text);
        QFETCH(const QString, page);
        const QDateTime last(QDate(2024, 5, 1), QTime(12, 0));
        const QVariantMap entry = Alerts::entry(
            {"0a", last.toSecsSinceEpoch() + 60, true, kind, shortage, disk, 12, "1f", "Anna's %1 phone", last.toSecsSinceEpoch()},
            QLocale(QLocale::English, QLocale::UnitedStates));
        QCOMPARE(entry[u"title"_s].toString(), title);
        QVERIFY2(entry[u"text"_s].toString().startsWith(text), qPrintable(entry[u"text"_s].toString()));
        QVERIFY2(entry[u"page"_s].toString().contains(page), qPrintable(entry[u"page"_s].toString()));
        QCOMPARE(entry[u"id"_s].toString(), u"0a"_s);
        QCOMPARE(entry[u"updatedAt"_s].toDateTime(), last.addSecs(60));
        QVERIFY(entry[u"seen"_s].toBool());
        QCOMPARE(entry[u"deviceId"_s].toString(), u"1f"_s);
        QCOMPARE(entry[u"device"_s].toString(), u"Anna's %1 phone"_s);
    }

    void saysWhoSharedAnAlbumAndWhatTheUserMayDo()
    {
        elea::bridge::SharedAlbum shared{"0a", "1f", "50 %2 off", "Ben %1", elea::bridge::AlbumRole::Viewer, 60, true};
        QVariantMap entry = Alerts::entry(shared);
        QCOMPARE(entry[u"title"_s].toString(), u"Ben %1 shared “50 %2 off” with you"_s);
        QCOMPARE(entry[u"text"_s].toString(), u"You can look at it."_s);
        QCOMPARE(entry[u"id"_s].toString(), u"0a"_s);
        QCOMPARE(entry[u"album"_s].toString(), u"1f"_s);
        QCOMPARE(entry[u"name"_s].toString(), u"50 %2 off"_s);
        QCOMPARE(entry[u"updatedAt"_s].toDateTime(), QDateTime::fromSecsSinceEpoch(60));
        QVERIFY(entry[u"seen"_s].toBool());
        shared.role = elea::bridge::AlbumRole::Contributor;
        entry = Alerts::entry(shared);
        QCOMPARE(entry[u"text"_s].toString(), u"You can look at it and add photos of yours."_s);
    }

    void saysWhatGuestsSentAndWhenItGoes()
    {
        const QLocale english(QLocale::English, QLocale::UnitedStates);
        elea::bridge::GuestNotice notice{"0a", 3, "Mia %1 <b>", false, 0, 60, true};
        QVariantMap entry = Alerts::entry(notice, english);
        QCOMPARE(entry[u"title"_s].toString(), u"Mia %1 <b> (guest) sent 3 photo(s) and video(s)"_s);
        QCOMPARE(entry[u"id"_s].toString(), u"0a"_s);
        QCOMPARE(entry[u"updatedAt"_s].toDateTime(), QDateTime::fromSecsSinceEpoch(60));
        QVERIFY(entry[u"seen"_s].toBool());
        QVERIFY(entry[u"ofGuests"_s].toBool());

        notice.others = true;
        notice.guest = std::string(100, 'M');
        entry = Alerts::entry(notice, english);
        QCOMPARE(entry[u"title"_s].toString(), QString(39, u'M') + u"… (guest) and others sent 3 photo(s) and video(s)"_s);

        notice.expires_at = QDateTime(QDate(2024, 5, 1), QTime(12, 0)).toSecsSinceEpoch();
        entry = Alerts::entry(notice, english);
        QCOMPARE(entry[u"title"_s].toString(),
                 u"3 photo(s) and video(s) from guests will be deleted on May 1, 2024 unless you decide"_s);
    }
};

QTEST_GUILESS_MAIN(TestAlerts)
#include "tst_alerts.moc"
