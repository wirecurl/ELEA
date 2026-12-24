#include "lookrun.h"

#include <QThreadPool>

#include <algorithm>
#include <chrono>
#include <utility>

using namespace std::chrono_literals;

namespace {

// Of the photos that were missed.
constexpr qsizetype kNamed = 5;

} // namespace

LookRun::LookRun(QObject *parent)
    : QObject(parent)
{
    m_clock.setInterval(100ms);
    connect(&m_clock, &QTimer::timeout, this, [this] {
        const int done = m_run ? int((*m_run)->done()) : 0;
        if (std::exchange(m_done, done) != done)
            emit progressed();
    });
}

LookRun::~LookRun()
{
    if (m_run)
        (*m_run)->stop();
}

int LookRun::count() const
{
    return int(m_photos.size());
}

int LookRun::videos() const
{
    return m_videos;
}

int LookRun::later() const
{
    return m_later;
}

int LookRun::others() const
{
    return m_others;
}

bool LookRun::isRunning() const
{
    return m_run != nullptr;
}

int LookRun::done() const
{
    return m_done;
}

int LookRun::missed() const
{
    return int(m_missed.size());
}

QVariantList LookRun::named() const
{
    const QList<qint64> first = m_missed.first(std::min(kNamed, m_missed.size()));
    return {first.begin(), first.end()};
}

EditLooks::Problem LookRun::reason() const
{
    return m_reason;
}

void LookRun::ask(const QList<qint64> &keys)
{
    if (!m_library || m_run)
        return;
    elea::bridge::StylablePhotos found{};
    try {
        found = m_library->bridge().stylable(toRust(toKeys(keys)));
    } catch (const rust::Error &) {
        // The store is unreadable; there is nothing to lay a look on.
    }
    setPhotos(found);
}

void LookRun::setPhotos(const elea::bridge::StylablePhotos &found)
{
    m_photos = {found.photos.begin(), found.photos.end()};
    m_videos = int(found.videos);
    m_later = int(found.later);
    m_others = int(found.others);
    emit sorted();
    setMissed({}, EditLooks::Problem::None);
}

qint64 LookRun::example(bool offline) const
{
    if (!m_library || m_photos.isEmpty())
        return -1;
    return offline ? m_library->bridge().kept_photo(toRust(toKeys(m_photos))) : m_photos.first();
}

void LookRun::start(PhotoEditor *editor)
{
    if (!m_library || !editor || m_run)
        return;
    m_run = std::make_shared<const rust::Box<elea::bridge::Styling>>(elea::bridge::new_styling(editor->settings()));
    m_done = 0;
    emit progressed();
    emit runningChanged();
    m_clock.start();
    PhotoLibrary *library = m_library;
    const elea::bridge::Library *bridge = &library->bridge();
    library->longWorker().start([bridge, library, self = QPointer<LookRun>(this), run = m_run,
                                 keys = m_missed.isEmpty() ? m_photos : m_missed] {
        const auto styled = std::make_shared<const elea::bridge::PhotosStyled>(bridge->style_photos(toRust(toKeys(keys)), **run));
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, run, styled] {
                if (!self)
                    return;
                if (self->m_run == run)
                    self->setResult(*styled);
                else
                    self->tellSaved(styled->edited);
            },
            Qt::QueuedConnection);
    });
}

void LookRun::stop()
{
    if (!m_run)
        return;
    (*m_run)->stop();
    end();
}

void LookRun::setResult(const elea::bridge::PhotosStyled &styled)
{
    end();
    if (const auto problem = toProblem(styled.edited.error); problem != PhotoLibrary::Problem::None) {
        emit failed(problem, toQString(styled.edited.message));
        return;
    }
    QList<qint64> missed;
    auto reason = EditLooks::Problem::None;
    for (const auto &[key, problem] : styled.missed) {
        missed.append(key);
        // Being offline explains the most, and what is not ready is likely to be soon.
        const auto found = EditLooks::toReason(problem);
        reason = reason == EditLooks::Problem::None ? found : std::min(reason, found);
    }
    setMissed(missed, reason);
    tellSaved(styled.edited);
    emit finished();
}

void LookRun::end()
{
    m_clock.stop();
    m_run.reset();
    emit runningChanged();
}

void LookRun::tellSaved(const elea::bridge::PhotosEdited &edited)
{
    if (edited.count > 0)
        emit saved(int(edited.count), toQString(edited.undo));
}

void LookRun::setMissed(QList<qint64> keys, EditLooks::Problem reason)
{
    if (m_missed == keys && m_reason == reason)
        return;
    m_missed = std::move(keys);
    m_reason = reason;
    emit missedChanged();
}
