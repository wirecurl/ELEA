#include "guestfiles.h"

#include "datetexts.h"
#include "librarycall.h"

#include <QDateTime>
#include <QLocale>

#include <algorithm>
#include <utility>

using namespace Qt::StringLiterals;
using elea::bridge::GuestDuplicate;
using elea::bridge::GuestFileState;

namespace {

constexpr qsizetype kLetters = 40;
constexpr qint64 kDay = 24 * 60 * 60;

GuestFiles::State toState(GuestFileState state)
{
    switch (state) {
    case GuestFileState::Ready:
        return GuestFiles::State::Ready;
    case GuestFileState::Unreadable:
        return GuestFiles::State::Unreadable;
    case GuestFileState::Checking:
        break;
    }
    return GuestFiles::State::Checking;
}

QString duplicateText(GuestDuplicate duplicate)
{
    switch (duplicate) {
    case GuestDuplicate::Same:
        return GuestFiles::tr("You already have this");
    case GuestDuplicate::Similar:
        return GuestFiles::tr("You have a similar one");
    case GuestDuplicate::SameInTrash:
        return GuestFiles::tr("Already in your trash");
    case GuestDuplicate::SimilarInTrash:
        return GuestFiles::tr("A similar one is in your trash");
    case GuestDuplicate::None:
        break;
    }
    return {};
}

QString dayText(qint64 seconds)
{
    const QLocale locale;
    return locale.toString(QDateTime::fromSecsSinceEpoch(seconds).date(), dateFormat(locale));
}

QString joined(QStringList parts)
{
    parts.removeAll(QString());
    return parts.join(u"  ·  "_s);
}

} // namespace

GuestFiles::GuestFiles(QObject *parent)
    : TileNotes(parent)
{
    connect(this, &GuestFiles::changed, this, &TileNotes::notesChanged);
}

GuestFiles::~GuestFiles()
{
    if (m_library)
        m_library->bridge().forget_guest_files();
}

PhotoLibrary *GuestFiles::library() const
{
    return m_library;
}

void GuestFiles::setLibrary(PhotoLibrary *library)
{
    if (m_library == library)
        return;
    if (m_library)
        disconnect(m_library, nullptr, this, nullptr);
    m_library = library;
    if (m_library)
        connect(m_library, &PhotoLibrary::guestsChanged, this, &GuestFiles::follow);
    emit libraryChanged();
    follow();
}

GuestFiles::Filter GuestFiles::filter() const
{
    return m_filter;
}

void GuestFiles::setFilter(Filter filter)
{
    if (m_filter == filter)
        return;
    m_filter = filter;
    setProblem(PhotoLibrary::Problem::None);
    follow();
    emit filterChanged();
}

QString GuestFiles::scopeId() const
{
    return m_filter == Filter::Refused ? u"refused"_s : u"waiting"_s;
}

int GuestFiles::count() const
{
    return int(m_files.size());
}

bool GuestFiles::known() const
{
    return m_known;
}

bool GuestFiles::current() const
{
    return m_current;
}

bool GuestFiles::loading() const
{
    return m_loading;
}

PhotoLibrary::Problem GuestFiles::problem() const
{
    return m_problem;
}

void GuestFiles::load()
{
    if (!m_library)
        return;
    if (m_loading) {
        m_loadAgain = true;
        return;
    }
    m_loading = true;
    m_loadAgain = false;
    emit loadingChanged();
    askLibrary(m_library.data(), this,
               [refused = m_filter == Filter::Refused](const elea::bridge::Library &library) {
                   return library.load_guest_files(refused);
               },
               [filter = m_filter](GuestFiles *self, const elea::bridge::Outcome &outcome) {
                   self->m_loading = false;
                   if (filter == self->m_filter)
                       self->setProblem(toProblem(outcome.error));
                   if (self->m_loadAgain || filter != self->m_filter)
                       self->load();
                   else
                       emit self->loadingChanged();
               });
}

void GuestFiles::follow()
{
    if (m_library)
        setList(m_library->bridge().guest_files(m_filter == Filter::Refused));
    else
        setList({});
}

void GuestFiles::setList(const elea::bridge::GuestList &list)
{
    m_batches.clear();
    m_batches.reserve(list.batches.size());
    for (const auto &batch : list.batches) {
        const QString link = toQString(batch.link);
        const QString album = toQString(batch.album);
        m_batches.push_back({toQString(batch.guest),
                             joined({batch.has_album ? tr("For %1").arg(album) : tr("The album no longer exists"),
                                     link.isEmpty() ? QString() : tr("through “%1”").arg(link)}),
                             batch.has_album ? album : QString(), batch.sent_at, 0, 0, 0});
    }
    m_files.clear();
    m_files.reserve(qsizetype(list.files.size()));
    int index = 0;
    for (const auto &file : list.files) {
        Batch &batch = m_batches[file.batch];
        if (batch.count++ == 0)
            batch.first = index;
        batch.deletedAt = batch.count == 1 ? file.deleted_at : std::min(batch.deletedAt, qint64(file.deleted_at));
        const State state = toState(file.state);
        const bool timed = file.is_video && file.duration_ms > 0;
        m_files.insert(file.key, {toQString(file.id), file.batch, state, file.is_video,
                                  timed ? lengthText(qint64(file.duration_ms)) : QString(), noteFor(file, state)});
        ++index;
    }
    m_known = list.is_known;
    m_current = list.is_current;
    emit changed();
}

QString GuestFiles::noteFor(const elea::bridge::GuestFile &file, State state) const
{
    if (state == State::Checking)
        return tr("Being checked");
    if (state == State::Unreadable)
        return tr("Can’t be read");
    QString expiry;
    if (m_filter == Filter::Refused) {
        const qint64 left = std::max<qint64>(0, file.deleted_at - QDateTime::currentSecsSinceEpoch());
        // One that has begun counts.
        const int days = int((left + kDay - 1) / kDay);
        expiry = days == 0 ? tr("Deleted soon") : tr("%Ln day(s) left", nullptr, days);
    }
    return joined({duplicateText(file.duplicate), expiry});
}

QVariantMap GuestFiles::fileOf(qint64 key) const
{
    const auto file = m_files.constFind(key);
    if (file == m_files.cend())
        return {};
    QStringList called{file->video ? tr("Video") : tr("Photo"), file->length, named(m_batches[file->batch].guest), file->note};
    called.removeAll(QString());
    return {{u"state"_s, QVariant::fromValue(file->state)},
            {u"video"_s, file->video},
            {u"length"_s, file->length},
            {u"note"_s, file->note},
            {u"called"_s, called.join(u", "_s)}};
}

QVariantMap GuestFiles::batchOf(qint64 key) const
{
    const auto file = m_files.constFind(key);
    if (file == m_files.cend())
        return {};
    const Batch &batch = m_batches[file->batch];
    // Refused ones go one by one, which their tiles tell.
    const bool ends = m_filter == Filter::Waiting;
    return {{u"name"_s, named(batch.guest)},
            {u"about"_s, batch.about},
            {u"times"_s, joined({dayText(batch.sentAt), ends ? tr("Will be deleted on %1").arg(dayText(batch.deletedAt)) : QString()})},
            {u"first"_s, batch.first},
            {u"count"_s, batch.count}};
}

QList<qint64> GuestFiles::acceptable(const QList<qint64> &keys) const
{
    QList<qint64> ready;
    std::ranges::copy_if(keys, std::back_inserter(ready), [this](qint64 key) {
        const auto file = m_files.constFind(key);
        return file != m_files.cend() && file->state == State::Ready;
    });
    return ready;
}

QString GuestFiles::obstacleOf(const QList<qint64> &keys) const
{
    int checking = 0;
    int unreadable = 0;
    int ready = 0;
    for (const qint64 key : keys) {
        const auto file = m_files.constFind(key);
        if (file == m_files.cend())
            continue;
        ++(file->state == State::Checking ? checking : file->state == State::Unreadable ? unreadable : ready);
    }
    if (checking + unreadable == 0)
        return {};
    if (ready > 0) {
        QStringList reasons;
        if (checking > 0)
            reasons.append(tr("%Ln still being checked", nullptr, checking));
        if (unreadable > 0)
            reasons.append(tr("%Ln that can’t be read", nullptr, unreadable));
        return tr("Stays here: %1").arg(QLocale().createSeparatedList(reasons));
    }
    return checking > 0 ? tr("Still being checked. You can accept it in a moment.")
                        : tr("The server can’t read this file, so it can only be declined.");
}

QStringList GuestFiles::idsOf(const QList<qint64> &keys) const
{
    QStringList ids;
    for (const qint64 key : keys) {
        if (const auto file = m_files.constFind(key); file != m_files.cend())
            ids.append(file->id);
    }
    return ids;
}

QStringList GuestFiles::albumsOf(const QList<qint64> &keys) const
{
    QStringList albums;
    for (const qint64 key : keys) {
        if (const auto file = m_files.constFind(key); file != m_files.cend())
            albums.append(m_batches[file->batch].album);
    }
    albums.removeAll(QString());
    albums.removeDuplicates();
    return albums;
}

QList<FoundPiece> GuestFiles::noteOf(qint64 key) const
{
    const auto file = m_files.constFind(key);
    const QString note = file == m_files.cend() ? QString() : joined({file->length, file->note});
    if (note.isEmpty())
        return {};
    return {{note, false}};
}

bool GuestFiles::hasNotes() const
{
    return !m_files.isEmpty();
}

QString GuestFiles::named(const QString &guest)
{
    return tr("%1 (guest)").arg(guest);
}

QString GuestFiles::withinSentence(const QString &name)
{
    if (name.size() <= kLetters)
        return name;
    QString cut = name.first(kLetters - 1);
    if (cut.back().isHighSurrogate())
        cut.chop(1);
    return cut.trimmed() + u'…';
}

void GuestFiles::setProblem(PhotoLibrary::Problem problem)
{
    if (m_problem == problem)
        return;
    m_problem = problem;
    emit problemChanged();
}
