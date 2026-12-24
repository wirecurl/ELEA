#include "alerts.h"

#include <QTest>

using namespace Qt::StringLiterals;
using elea::bridge::Alert;
using elea::bridge::AlertKind;
using elea::bridge::Shortage;

class TestAlerts : public QObject
{
    Q_OBJECT

private slots:
    void saysWhatIsWrongAndWhereToLook_data()
    {
        QTest::addColumn<AlertKind>("kind");
        QTest::addColumn<Shortage>("shortage");
        QTest::addColumn<bool>("originals");
        QTest::addColumn<QString>("title");
        QTest::addColumn<QString>("text");
        QTest::addColumn<QString>("page");
        const auto space = u"The server is running out of disk space"_s;
        const auto previews = u"The disk with the previews is filling up"_s;
        QTest::newRow("little space") << AlertKind::Space << Shortage::Low << true << space << u"Everything still works."_s << u"Storage"_s;
        QTest::newRow("previews wait") << AlertKind::Space << Shortage::DerivedWaits << true << space << u"Files are still taken"_s << u"Storage"_s;
        QTest::newRow("uploads wait") << AlertKind::Space << Shortage::Full << true << space << u"Uploads, phone backups"_s << u"Storage"_s;
        QTest::newRow("disk of the previews") << AlertKind::Space << Shortage::DerivedWaits << false << previews << u"Files are still taken"_s << u"Storage"_s;
        QTest::newRow("snapshot failed") << AlertKind::SnapshotFailed << Shortage::Low << false << u"The nightly snapshot of the database failed"_s << u"Snapshots are"_s << u"Backups"_s;
        QTest::newRow("no snapshot") << AlertKind::SnapshotOverdue << Shortage::Low << false << u"No snapshot of the database for two days"_s << u"Snapshots are"_s << u"Backups"_s;
        QTest::newRow("damage") << AlertKind::Damage << Shortage::Low << false << u"12 original(s) are damaged or missing"_s << u"The integrity check"_s << u"Integrity"_s;
        QTest::newRow("silent device") << AlertKind::SilentDevice << Shortage::Low << false << u"Nothing heard from Anna's %1 phone since May 1, 2024"_s << u"It used to back up"_s << u"Account"_s;
    }

    void saysWhatIsWrongAndWhereToLook()
    {
        QFETCH(const AlertKind, kind);
        QFETCH(const Shortage, shortage);
        QFETCH(const bool, originals);
        QFETCH(const QString, title);
        QFETCH(const QString, text);
        QFETCH(const QString, page);
        const QDateTime last(QDate(2024, 5, 1), QTime(12, 0));
        const QVariantMap entry = Alerts::entry(
            {"0a", last.toSecsSinceEpoch() + 60, true, kind, shortage, originals, 12, "1f", "Anna's %1 phone", last.toSecsSinceEpoch()},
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
};

QTEST_GUILESS_MAIN(TestAlerts)
#include "tst_alerts.moc"
