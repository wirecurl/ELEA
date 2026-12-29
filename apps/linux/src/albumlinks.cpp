#include "albumlinks.h"

#include "datetexts.h"
#include "librarycall.h"

#include <QClipboard>
#include <QDateTime>
#include <QGuiApplication>
#include <QLocale>
#include <QMimeData>

#include <memory>
#include <utility>

using namespace Qt::StringLiterals;

namespace {

QString toText(QDate day)
{
    const QLocale locale;
    return locale.toString(day, dateFormat(locale));
}

AlbumLinks::Access toAccess(elea::bridge::LinkAccess access)
{
    using elea::bridge::LinkAccess;
    switch (access) {
    case LinkAccess::View:
        return AlbumLinks::Access::View;
    case LinkAccess::ViewAndAdd:
        return AlbumLinks::Access::ViewAndAdd;
    case LinkAccess::Add:
        return AlbumLinks::Access::Add;
    }
    Q_UNREACHABLE_RETURN(AlbumLinks::Access::View);
}

} // namespace

AlbumLinks::AlbumLinks(QObject *parent)
    : QObject(parent)
{
}

QString AlbumLinks::album() const
{
    return m_album;
}

void AlbumLinks::setAlbum(const QString &album)
{
    if (m_album == album)
        return;
    m_album = album;
    m_status = Status::None;
    m_links.clear();
    m_shareable = false;
    forgetAddress();
    emit albumChanged();
    emit changed();
}

AlbumLinks::Status AlbumLinks::status() const
{
    return m_status;
}

PhotoLibrary::Problem AlbumLinks::problem() const
{
    return m_problem;
}

QVariantList AlbumLinks::links() const
{
    return m_links;
}

bool AlbumLinks::shareable() const
{
    return m_shareable;
}

bool AlbumLinks::busy() const
{
    return m_busy;
}

QString AlbumLinks::address() const
{
    return m_address;
}

void AlbumLinks::load()
{
    if (!m_library || m_status == Status::Asking)
        return;
    m_status = Status::Asking;
    emit changed();
    askLibrary(
        m_library.data(), this,
        [album = m_album.toUtf8()](const elea::bridge::Library &library) { return library.album_links(toRust(album)); },
        [album = m_album](AlbumLinks *self, const elea::bridge::AlbumLinksResult &result) {
            if (self->m_album == album)
                self->setLinks(result);
        });
}

// Asks for a change, reads the links again and lets done() tell of it. A refusal as well says that what is shown is out
// of date.
template <typename Call, typename Done>
void AlbumLinks::start(Call call, Done done)
{
    if (!m_library || m_busy)
        return;
    m_busy = true;
    emit busyChanged();
    using Outcome = std::invoke_result_t<Call, const elea::bridge::Library &, rust::Str>;
    struct Answer {
        Outcome outcome;
        elea::bridge::AlbumLinksResult links;
    };
    askLibrary(
        m_library.data(), this,
        [album = m_album.toUtf8(), call = std::move(call)](const elea::bridge::Library &library) {
            Outcome outcome = call(library, toRust(album));
            return Answer{std::move(outcome), library.album_links(toRust(album))};
        },
        [album = m_album, done = std::move(done)](AlbumLinks *self, const Answer &answer) {
            const bool current = self->m_album == album;
            if (current)
                self->setLinks(answer.links);
            self->m_busy = false;
            emit self->busyChanged();
            if (!current)
                return;
            const PhotoLibrary::Problem problem = toProblem(answer.outcome.error);
            if (problem == PhotoLibrary::Problem::None)
                done(self, answer.outcome);
            else
                emit self->failed(problem, toQString(answer.outcome.message));
        });
}

elea::bridge::NewAlbumLink AlbumLinks::newLink(const QString &label, const QString &lastDay, const QString &password,
                                               bool allowDownloads, bool originals, bool acceptsFuturePhotos)
{
    const QDate day = QDate::fromString(lastDay, Qt::ISODate);
    elea::bridge::NewAlbumLink link{};
    link.label = rust::String(label.toStdString());
    link.expires = day.isValid();
    link.expires_at = link.expires ? day.endOfDay().toSecsSinceEpoch() : 0;
    link.password = rust::String(password.toStdString());
    link.allows_downloads = allowDownloads;
    link.gives_originals = allowDownloads && originals;
    link.accepts_future_photos = acceptsFuturePhotos;
    return link;
}

void AlbumLinks::create(const QString &label, const QString &lastDay, const QString &password, bool allowDownloads,
                        bool originals, bool acceptsFuturePhotos)
{
    start([link = newLink(label, lastDay, password, allowDownloads, originals, acceptsFuturePhotos)](
              const elea::bridge::Library &library, rust::Str album) { return library.create_album_link(album, link); },
          [](AlbumLinks *self, const elea::bridge::CreatedLink &created) { self->setCreated(created); });
}

void AlbumLinks::setCreated(const elea::bridge::CreatedLink &created)
{
    m_address = toQString(created.address);
    emit addressChanged();
    emit this->created();
}

void AlbumLinks::revoke(const QString &link)
{
    start([link = link.toUtf8()](const elea::bridge::Library &library,
                                 rust::Str album) { return library.revoke_album_link(album, toRust(link)); },
          [](AlbumLinks *self, const elea::bridge::Outcome &) { emit self->revoked(); });
}

void AlbumLinks::copyAddress() const
{
    auto data = std::make_unique<QMimeData>();
    data->setText(m_address);
    // Whoever has the address sees the album, so clipboard managers that know this hint do not keep it.
    data->setData(u"x-kde-passwordManagerHint"_s, "secret");
    QGuiApplication::clipboard()->setMimeData(data.release());
}

void AlbumLinks::forgetAddress()
{
    if (m_address.isEmpty())
        return;
    m_address.clear();
    emit addressChanged();
}

int AlbumLinks::passwordLength(const QString &password)
{
    return int(password.toUtf8().size());
}

QString AlbumLinks::dayText(const QString &day)
{
    return toText(QDate::fromString(day, Qt::ISODate));
}

void AlbumLinks::setLinks(const elea::bridge::AlbumLinksResult &result)
{
    m_problem = toProblem(result.error);
    m_status = m_problem == PhotoLibrary::Problem::None ? Status::Ready : Status::Failed;
    m_links.clear();
    const qint64 now = QDateTime::currentSecsSinceEpoch();
    const auto dayOf = [](qint64 seconds) { return toText(QDateTime::fromSecsSinceEpoch(seconds).date()); };
    for (const auto &link : result.links) {
        m_links.append(QVariantMap{{u"id"_s, toQString(link.id)},
                                   {u"label"_s, toQString(link.label)},
                                   {u"created"_s, dayOf(link.created_at)},
                                   {u"expires"_s, link.expires ? dayOf(link.expires_at) : QString()},
                                   {u"expired"_s, link.expires && link.expires_at <= now},
                                   {u"password"_s, link.has_password},
                                   {u"downloads"_s, link.allows_downloads},
                                   {u"originals"_s, link.gives_originals},
                                   {u"access"_s, QVariant::fromValue(toAccess(link.access))}});
    }
    m_shareable = result.shareable;
    emit changed();
}
