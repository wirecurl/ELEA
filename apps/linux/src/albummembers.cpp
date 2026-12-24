#include "albummembers.h"

#include "household.h"

#include <QThreadPool>

#include <memory>
#include <optional>
#include <utility>

using namespace Qt::StringLiterals;

AlbumMembers::AlbumMembers(QObject *parent)
    : QObject(parent)
{
}

PhotoLibrary *AlbumMembers::library() const
{
    return m_library;
}

void AlbumMembers::setLibrary(PhotoLibrary *library)
{
    if (m_library == library)
        return;
    m_library = library;
    emit libraryChanged();
}

QString AlbumMembers::album() const
{
    return m_album;
}

void AlbumMembers::setAlbum(const QString &album)
{
    if (m_album == album)
        return;
    m_album = album;
    m_status = Status::None;
    m_candidatesStatus = Status::None;
    m_candidates.clear();
    emit albumChanged();
    emit changed();
    emit candidatesChanged();
}

AlbumMembers::Status AlbumMembers::status() const
{
    return m_status;
}

PhotoLibrary::Problem AlbumMembers::problem() const
{
    return m_problem;
}

QVariantMap AlbumMembers::owner() const
{
    return m_owner;
}

QVariantList AlbumMembers::members() const
{
    return m_members;
}

bool AlbumMembers::allowsDownloads() const
{
    return m_allowsDownloads;
}

bool AlbumMembers::shareable() const
{
    return m_shareable;
}

QVariantList AlbumMembers::candidates() const
{
    return m_candidates;
}

AlbumMembers::Status AlbumMembers::candidatesStatus() const
{
    return m_candidatesStatus;
}

PhotoLibrary::Problem AlbumMembers::candidatesProblem() const
{
    return m_candidatesProblem;
}

bool AlbumMembers::busy() const
{
    return m_busy;
}

// Asks the library on a worker. take() gets what it answered, unless this object is gone or about another album by then.
template <typename Ask, typename Take>
void AlbumMembers::ask(Ask ask, Take take)
{
    PhotoLibrary *library = m_library;
    const elea::bridge::Library *bridge = &library->bridge();
    library->workers().start([bridge, library, self = QPointer<AlbumMembers>(this), album = m_album.toUtf8(),
                              ask = std::move(ask), take = std::move(take)] {
        auto answer = std::make_shared<decltype(ask(*bridge, toRust(album)))>(ask(*bridge, toRust(album)));
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, album, answer, take] {
                if (self)
                    take(self.data(), *answer, self->m_album.toUtf8() == album);
            },
            Qt::QueuedConnection);
    });
}

void AlbumMembers::load()
{
    if (!m_library || m_status == Status::Asking)
        return;
    m_status = Status::Asking;
    emit changed();
    ask([](const elea::bridge::Library &library, rust::Str album) { return library.album_sharing(album); },
        [](AlbumMembers *self, const elea::bridge::AlbumSharing &sharing, bool current) {
            if (current)
                self->setSharing(sharing);
        });
}

void AlbumMembers::loadCandidates()
{
    if (!m_library || m_candidatesStatus == Status::Asking)
        return;
    m_candidatesStatus = Status::Asking;
    m_candidates.clear();
    emit candidatesChanged();
    ask([](const elea::bridge::Library &library, rust::Str album) { return library.album_candidates(album); },
        [](AlbumMembers *self, const elea::bridge::PeopleResult &result, bool current) {
            if (current)
                self->setCandidates(result);
        });
}

void AlbumMembers::share(const QString &user, bool canAdd, bool acceptsFuturePhotos)
{
    start(Change::Share, [user = user.toUtf8(), canAdd, acceptsFuturePhotos](const elea::bridge::Library &library, rust::Str album) {
        return library.share_album(album, toRust(user), canAdd, acceptsFuturePhotos);
    });
}

void AlbumMembers::setRole(const QString &user, bool canAdd)
{
    start(Change::SetRole, [user = user.toUtf8(), canAdd](const elea::bridge::Library &library, rust::Str album) {
        return library.share_album(album, toRust(user), canAdd, false);
    });
}

void AlbumMembers::unshare(const QString &user)
{
    start(Change::Unshare, [user = user.toUtf8()](const elea::bridge::Library &library, rust::Str album) {
        return library.unshare_album(album, toRust(user));
    });
}

void AlbumMembers::allowDownloads(bool allow)
{
    start(Change::AllowDownloads, [allow](const elea::bridge::Library &library, rust::Str album) {
        return library.allow_album_downloads(album, allow);
    });
}

void AlbumMembers::leave()
{
    start(Change::Leave, [](const elea::bridge::Library &library, rust::Str album) { return library.leave_album(album); });
}

void AlbumMembers::start(Change change, Call call)
{
    if (!m_library || m_busy)
        return;
    m_busy = true;
    emit busyChanged();
    struct Answer {
        elea::bridge::Outcome outcome;
        std::optional<elea::bridge::AlbumSharing> sharing;
    };
    ask(
        [change, call = std::move(call)](const elea::bridge::Library &library, rust::Str album) {
            Answer answer{call(library, album), std::nullopt};
            // A refusal as well says that what is shown is out of date.
            if (change != Change::Leave)
                answer.sharing = library.album_sharing(album);
            return answer;
        },
        [change](AlbumMembers *self, const Answer &answer, bool current) {
            if (answer.sharing && current)
                self->setSharing(*answer.sharing);
            self->m_busy = false;
            emit self->busyChanged();
            const PhotoLibrary::Problem problem = toProblem(answer.outcome.error);
            if (problem == PhotoLibrary::Problem::None)
                emit self->done(change);
            else
                emit self->failed(problem, toQString(answer.outcome.message));
        });
}

void AlbumMembers::setSharing(const elea::bridge::AlbumSharing &sharing)
{
    m_problem = toProblem(sharing.error);
    m_status = m_problem == PhotoLibrary::Problem::None ? Status::Ready : Status::Failed;
    m_owner = {{u"name"_s, toQString(sharing.owner.name)}, {u"isUser"_s, sharing.owner.is_user}};
    m_members.clear();
    for (const auto &member : sharing.members) {
        m_members.append(QVariantMap{{u"id"_s, toQString(member.id)},
                                     {u"name"_s, toQString(member.name)},
                                     {u"isUser"_s, member.is_user},
                                     {u"canAdd"_s, member.can_add},
                                     {u"count"_s, member.count}});
    }
    m_allowsDownloads = sharing.allows_downloads;
    m_shareable = sharing.shareable;
    emit changed();
}

void AlbumMembers::setCandidates(const elea::bridge::PeopleResult &result)
{
    m_candidatesProblem = toProblem(result.error);
    m_candidatesStatus = m_candidatesProblem == PhotoLibrary::Problem::None ? Status::Ready : Status::Failed;
    m_candidates = toChoices(result.people);
    emit candidatesChanged();
}
