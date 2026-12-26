#include "recognition.h"

#include "collections.h"
#include "librarycall.h"

#include <QLocale>

#include <chrono>
#include <utility>

using namespace Qt::StringLiterals;

namespace {

constexpr std::chrono::seconds kAskAgain{30};

bool isDone(const elea::bridge::Recognition &recognition)
{
    return recognition.state == elea::bridge::RecognitionState::Complete;
}

QString noteOf(const elea::bridge::Recognition &recognition)
{
    switch (recognition.state) {
    case elea::bridge::RecognitionState::Off:
        return Recognition::tr("Smart search is off, so nothing new is recognised here. What was found stays.");
    case elea::bridge::RecognitionState::ModelMissing:
        return Recognition::tr("The server does not have the model for this yet. It goes on once it is there.");
    case elea::bridge::RecognitionState::Unavailable:
        return Recognition::tr("The server cannot recognise anything at the moment.");
    case elea::bridge::RecognitionState::Working:
        return Recognition::tr("%1 of %2 photos looked at so far.")
            .arg(QLocale().toString(qulonglong(recognition.read)), QLocale().toString(qulonglong(recognition.total)));
    case elea::bridge::RecognitionState::Complete:
        return {};
    }
    Q_UNREACHABLE_RETURN(QString());
}

} // namespace

Recognition::Recognition(QObject *parent)
    : QObject(parent)
{
    m_again.setSingleShot(true);
    m_again.setInterval(kAskAgain);
    connect(&m_again, &QTimer::timeout, this, &Recognition::ask);
}

PhotoLibrary *Recognition::library() const
{
    return m_library;
}

void Recognition::setLibrary(PhotoLibrary *library)
{
    if (m_library == library)
        return;
    if (m_library)
        disconnect(m_library, nullptr, this, nullptr);
    m_library = library;
    if (library) {
        // Another account or other libraries, of which the server says something else.
        connect(library, &PhotoLibrary::accountChanged, this, &Recognition::forget);
        connect(library, &PhotoLibrary::libraryFilterChanged, this, &Recognition::forget);
        connect(library, &PhotoLibrary::collectionsChanged, this, &Recognition::changed);
        connect(library, &PhotoLibrary::problemChanged, this, [this] {
            if (m_library->problem() == PhotoLibrary::Problem::None && (!m_progress || isUnfinished()))
                ask();
        });
    }
    emit libraryChanged();
    forget();
}

bool Recognition::active() const
{
    return m_active;
}

void Recognition::setActive(bool active)
{
    if (m_active == active)
        return;
    m_active = active;
    emit activeChanged();
    ask();
}

QString Recognition::collection() const
{
    return m_collection;
}

void Recognition::setCollection(const QString &collection)
{
    if (m_collection == collection)
        return;
    m_collection = collection;
    emit collectionChanged();
    emit changed();
    ask();
}

bool Recognition::isConcerned() const
{
    return m_collection.isEmpty() || collectionGroup(m_collection) == PhotoLibrary::CollectionGroup::Content;
}

bool Recognition::concernsContents() const
{
    return m_collection.isEmpty() || collectionContent(m_collection).has_value();
}

bool Recognition::concernsCodes() const
{
    return isConcerned() && !collectionContent(m_collection);
}

bool Recognition::isUnfinished() const
{
    return m_progress && m_progress->recognises
           && ((concernsContents() && !isDone(m_progress->contents)) || (concernsCodes() && !isDone(m_progress->qr_codes)));
}

QStringList Recognition::notes() const
{
    if (!isConcerned())
        return {};
    if (!m_progress) {
        const bool said = m_problem == PhotoLibrary::Problem::None || m_problem == PhotoLibrary::Problem::Offline;
        return said ? QStringList() : QStringList{tr("How many photos were looked at could not be loaded.")};
    }
    if (!m_progress->recognises)
        return {};
    const QString ofContents = concernsContents() ? noteOf(m_progress->contents) : QString();
    const QString ofCodes = concernsCodes() ? noteOf(m_progress->qr_codes) : QString();
    QStringList notes;
    if (!m_collection.isEmpty() || ofContents == ofCodes) {
        notes << (ofContents.isEmpty() ? ofCodes : ofContents);
    } else {
        if (!ofContents.isEmpty())
            notes << tr("Documents, receipts, handwriting and illustrations: %1").arg(ofContents);
        if (!ofCodes.isEmpty())
            notes << tr("QR codes: %1").arg(ofCodes);
    }
    notes.removeAll(QString());
    return notes;
}

Recognition::Emptiness Recognition::emptiness() const
{
    if (!isConcerned())
        return Emptiness::Certain;
    if (!m_library || m_library->collectionsState() == PhotoLibrary::Collections::Unread)
        return Emptiness::Asking;
    if (m_library->collectionsState() == PhotoLibrary::Collections::Incomplete || !m_library->collectionsComplete())
        return Emptiness::Fetching;
    if (!m_progress)
        return m_problem == PhotoLibrary::Problem::None ? Emptiness::Asking : Emptiness::SoFar;
    return isUnfinished() ? Emptiness::SoFar : Emptiness::Certain;
}

void Recognition::ask()
{
    m_again.stop();
    ++m_generation;
    if (!m_library || !m_active || !isConcerned())
        return;
    const auto progress = [](const elea::bridge::Library &bridge) { return bridge.collection_progress(); };
    askLibrary(m_library, this, progress,
               [generation = m_generation](Recognition *self, const elea::bridge::CollectionProgress &progress) {
                   if (self->m_generation == generation)
                       self->setProgress(progress);
               });
}

void Recognition::setProgress(const elea::bridge::CollectionProgress &progress)
{
    if (progress.error == elea::bridge::ErrorKind::None)
        m_progress = progress;
    // What it said before still tells more.
    else if (!m_progress)
        m_problem = toProblem(progress.error);
    if (m_active && (!m_progress || isUnfinished()))
        m_again.start();
    emit changed();
}

void Recognition::forget()
{
    m_progress.reset();
    m_problem = PhotoLibrary::Problem::None;
    emit changed();
    ask();
}
