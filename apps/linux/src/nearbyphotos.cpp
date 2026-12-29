#include "nearbyphotos.h"

#include <QThreadPool>

#include <chrono>
#include <utility>

using namespace std::chrono_literals;

NearbyPhotos::NearbyPhotos(QObject *parent)
    : QObject(parent)
{
    m_patience.setSingleShot(true);
    m_patience.setInterval(700ms);
    connect(&m_patience, &QTimer::timeout, this, &NearbyPhotos::waiting);
}

PhotoLibrary *NearbyPhotos::library() const
{
    return m_library;
}

void NearbyPhotos::setLibrary(PhotoLibrary *library)
{
    if (m_library == library)
        return;
    cancel();
    m_library = library;
    emit libraryChanged();
}

void NearbyPhotos::find(qint64 key)
{
    if (!m_library)
        return;
    cancel();
    m_patience.start();
    PhotoLibrary *library = m_library;
    library->workers().start([library, self = QPointer<NearbyPhotos>(this), question = m_question, key] {
        auto answer = library->bridge().nearby(key);
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(library, [self, question, key, answer = std::move(answer)] {
            if (!self || self->m_question != question)
                return;
            self->m_patience.stop();
            if (answer.error == elea::bridge::ErrorKind::None)
                emit self->found(key, QList<qint64>(answer.keys.begin(), answer.keys.end()));
            else
                emit self->failed(toProblem(answer.error), toQString(answer.message));
        }, Qt::QueuedConnection);
    });
}

void NearbyPhotos::cancel()
{
    ++m_question;
    m_patience.stop();
}
