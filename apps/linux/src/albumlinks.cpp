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

elea::bridge::LinkAccess toBridge(AlbumLinks::Access access)
{
    using elea::bridge::LinkAccess;
    switch (access) {
    case AlbumLinks::Access::View:
        return LinkAccess::View;
    case AlbumLinks::Access::ViewAndAdd:
        return LinkAccess::ViewAndAdd;
    case AlbumLinks::Access::Add:
        return LinkAccess::Add;
    }
    Q_UNREACHABLE_RETURN(LinkAccess::View);
}

// The last second of a day here, in seconds since 1970; none without a day.
std::optional<qint64> endOf(const QString &lastDay)
{
    const QDate day = QDate::fromString(lastDay, Qt::ISODate);
    return day.isValid() ? std::optional(day.endOfDay().toSecsSinceEpoch()) : std::nullopt;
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
    m_refusesGuests = false;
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

bool AlbumLinks::refusesGuests() const
{
    return m_refusesGuests;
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

elea::bridge::NewAlbumLink AlbumLinks::newLink(const LinkDraft &draft, bool acceptsFuturePhotos)
{
    const std::optional<qint64> end = endOf(draft.lastDay);
    elea::bridge::NewAlbumLink link{};
    link.label = rust::String(draft.label.trimmed().toStdString());
    link.expires = end.has_value();
    link.expires_at = end.value_or(0);
    if (draft.isProtected)
        link.password = rust::String(draft.password.toStdString());
    link.allows_downloads = draft.downloads && draft.access != Access::Add;
    link.gives_originals = link.allows_downloads && draft.originals;
    link.accepts_future_photos = acceptsFuturePhotos;
    link.access = toBridge(draft.access);
    return link;
}

void AlbumLinks::create(const LinkDraft &draft, bool acceptsFuturePhotos)
{
    start([link = newLink(draft, acceptsFuturePhotos)](const elea::bridge::Library &library,
                                                       rust::Str album) { return library.create_album_link(album, link); },
          [](AlbumLinks *self, const elea::bridge::CreatedLink &created) { self->setCreated(created); });
}

std::optional<elea::bridge::AlbumLinkChange> AlbumLinks::changeOf(const QVariantMap &link, const LinkDraft &draft)
{
    elea::bridge::AlbumLinkChange change{};
    const QString label = draft.label.trimmed();
    change.changes_label = label != link.value(u"label"_s).toString();
    change.label = rust::String(label.toStdString());

    // The days are compared, as a link may end at any hour of its last one.
    change.changes_expiry = draft.lastDay != link.value(u"lastDay"_s).toString();
    const std::optional<qint64> end = endOf(draft.lastDay);
    change.expires = end.has_value();
    change.expires_at = end.value_or(0);

    change.changes_password = draft.isProtected ? !draft.password.isEmpty() : link.value(u"password"_s).toBool();
    if (draft.isProtected)
        change.password = rust::String(draft.password.toStdString());

    const auto access = link.value(u"access"_s).value<Access>();
    change.changes_access = draft.access != access;
    change.access = toBridge(draft.access);

    const bool shows = draft.access != Access::Add;
    const bool downloads = link.value(u"downloads"_s).toBool();
    // Not allowed unseen for a link that shows nothing now and may later.
    change.allows_downloads = draft.downloads && (shows || downloads);
    change.changes_downloads = change.allows_downloads != downloads;
    change.gives_originals = draft.originals;
    change.changes_originals =
        shows && change.allows_downloads && draft.originals != link.value(u"originals"_s).toBool();

    const bool changes = change.changes_label || change.changes_expiry || change.changes_password
        || change.changes_downloads || change.changes_originals || change.changes_access;
    return changes ? std::optional(std::move(change)) : std::nullopt;
}

void AlbumLinks::change(const QVariantMap &link, const LinkDraft &draft)
{
    std::optional<elea::bridge::AlbumLinkChange> change = changeOf(link, draft);
    if (!change) {
        emit saved();
        return;
    }
    start([link = link.value(u"id"_s).toString().toUtf8(), change = *std::move(change)](
              const elea::bridge::Library &library,
              rust::Str album) { return library.change_album_link(album, toRust(link), change); },
          [](AlbumLinks *self, const elea::bridge::Outcome &) { emit self->saved(); });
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
    const auto dayOf = [](qint64 seconds) { return QDateTime::fromSecsSinceEpoch(seconds).date(); };
    for (const auto &link : result.links) {
        const QDate lastDay = link.expires ? dayOf(link.expires_at) : QDate();
        m_links.append(QVariantMap{{u"id"_s, toQString(link.id)},
                                   {u"label"_s, toQString(link.label)},
                                   {u"created"_s, toText(dayOf(link.created_at))},
                                   {u"expires"_s, link.expires ? toText(lastDay) : QString()},
                                   {u"lastDay"_s, lastDay.toString(Qt::ISODate)},
                                   {u"expired"_s, link.expires && link.expires_at <= now},
                                   {u"password"_s, link.has_password},
                                   {u"downloads"_s, link.allows_downloads},
                                   {u"originals"_s, link.gives_originals},
                                   {u"access"_s, QVariant::fromValue(toAccess(link.access))}});
    }
    m_shareable = result.shareable;
    m_refusesGuests = result.refuses_guests;
    emit changed();
}
