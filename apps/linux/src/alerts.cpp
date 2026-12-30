#include "alerts.h"

#include "datetexts.h"
#include "guestfiles.h"

#include <QDateTime>

using namespace Qt::StringLiterals;
using elea::bridge::AlertKind;
using elea::bridge::Disk;
using elea::bridge::Shortage;

QVariantMap Alerts::entry(const elea::bridge::Alert &alert, const QLocale &locale)
{
    QString title;
    QString text;
    // The app has none of these pages.
    QString page;
    switch (alert.kind) {
    case AlertKind::Space:
        title = alert.disk == Disk::Originals ? tr("The server is running out of disk space")
            : alert.disk == Disk::Database    ? tr("The disk with the database is filling up")
                                              : tr("The disk with the previews is filling up");
        if (alert.shortage == Shortage::Full)
            text = tr("Uploads, phone backups and imports wait until there is room, then go on by themselves. Nothing is lost.");
        else if (alert.shortage == Shortage::DerivedWaits)
            text = tr("Files are still taken, but new photos get no thumbnails, search or faces, and videos are not converted "
                      "until there is room. It goes on by itself then.");
        else
            text = tr("Everything still works. Make room soon, or move the library to a larger disk.");
        page = tr("You can look into it in the web app, under Administration → Storage.");
        break;
    case AlertKind::OriginalsAway:
        title = tr("The originals are out of reach");
        text = tr("The server does not get to their directory. Previews still show, but uploads, backups and work on "
                  "originals wait and go on by themselves once it is back. Nothing is lost. See whether the NAS is running "
                  "and on the network.");
        page = tr("You can look into it in the web app, under Administration → Storage.");
        break;
    case AlertKind::SnapshotFailed:
    case AlertKind::SnapshotOverdue:
        title = alert.kind == AlertKind::SnapshotFailed ? tr("The nightly snapshot of the database failed")
                                                        : tr("No snapshot of the database for two days");
        text = tr("Snapshots are what albums, people and accounts are restored from. Make one by hand to see what is wrong; "
                  "if that works, its copy beside the originals failed.");
        page = tr("You can do so in the web app, under Administration → Backups.");
        break;
    case AlertKind::Damage:
        title = tr("%Ln original(s) are damaged or missing", nullptr, int(alert.damaged));
        text = tr("The integrity check found it. Bring the files back from your backup while it still has them intact.");
        page = tr("Which ones they are is in the web app, under Administration → Integrity.");
        break;
    case AlertKind::SilentDevice: {
        const QDate last = QDateTime::fromSecsSinceEpoch(alert.last_seen_at).date();
        title = tr("Nothing heard from %1 since %2").arg(toQString(alert.device), locale.toString(last, dateFormat(locale)));
        text = tr("It used to back up regularly. Open Elea on it to see whether its photos are safe.");
        page = tr("All your devices are in the web app, under Account.");
        break;
    }
    }
    return {{u"id"_s, toQString(alert.id)},
            {u"title"_s, title},
            {u"text"_s, text},
            {u"page"_s, page},
            {u"updatedAt"_s, QDateTime::fromSecsSinceEpoch(alert.created_at)},
            {u"seen"_s, alert.seen},
            {u"deviceId"_s, toQString(alert.device_id)},
            {u"device"_s, toQString(alert.device)}};
}

QVariantMap Alerts::entry(const elea::bridge::SharedAlbum &shared)
{
    const QString name = toQString(shared.name);
    return {{u"id"_s, toQString(shared.id)},
            {u"title"_s, tr("%1 shared “%2” with you").arg(toQString(shared.owner), name)},
            {u"text"_s, shared.role == elea::bridge::AlbumRole::Viewer ? tr("You can look at it.")
                                                                       : tr("You can look at it and add photos of yours.")},
            {u"album"_s, toQString(shared.album)},
            {u"name"_s, name},
            {u"updatedAt"_s, QDateTime::fromSecsSinceEpoch(shared.created_at)},
            {u"seen"_s, shared.seen}};
}

QVariantMap Alerts::entry(const elea::bridge::GuestNotice &notice, const QLocale &locale)
{
    const int count = int(notice.count);
    QString title;
    if (notice.expires_at > 0) {
        const QDate day = QDateTime::fromSecsSinceEpoch(notice.expires_at).date();
        title = tr("%Ln photo(s) and video(s) from guests will be deleted on %1 unless you decide", nullptr, count)
                    .arg(locale.toString(day, dateFormat(locale)));
    } else {
        const QString guest = GuestFiles::named(GuestFiles::withinSentence(toQString(notice.guest)));
        title = (notice.others ? tr("%1 and others sent %Ln photo(s) and video(s)", nullptr, count)
                               : tr("%1 sent %Ln photo(s) and video(s)", nullptr, count))
                    .arg(guest);
    }
    return {{u"id"_s, toQString(notice.id)},
            {u"title"_s, title},
            {u"ofGuests"_s, true},
            {u"updatedAt"_s, QDateTime::fromSecsSinceEpoch(notice.updated_at)},
            {u"seen"_s, notice.seen}};
}
