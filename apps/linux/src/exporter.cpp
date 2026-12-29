#include "exporter.h"

#include <QFileInfo>

#include <chrono>

Exporter::Exporter(QObject *parent)
    : QObject(parent)
{
    m_look.setInterval(std::chrono::milliseconds(200));
    connect(&m_look, &QTimer::timeout, this, [this] { setWaiting(m_control && (*m_control)->waits()); });
}

PhotoLibrary *Exporter::library() const
{
    return m_library;
}

void Exporter::setLibrary(PhotoLibrary *library)
{
    if (m_library == library)
        return;
    m_library = library;
    emit libraryChanged();
}

Exporter::Status Exporter::status() const
{
    return m_status;
}

PhotoLibrary::Problem Exporter::problem() const
{
    return m_problem;
}

bool Exporter::isWaiting() const
{
    return m_waiting;
}

QString Exporter::fileName() const
{
    return QFileInfo(m_path).fileName();
}

QUrl Exporter::folder() const
{
    return m_path.isEmpty() ? QUrl() : QUrl::fromLocalFile(QFileInfo(m_path).absolutePath());
}

void Exporter::exportOriginal(qint64 key, const QUrl &folder)
{
    ++m_generation;
    if (!m_library || !folder.isLocalFile()) {
        setStatus(Status::Failed, PhotoLibrary::Problem::Other, {});
        return;
    }
    setStatus(Status::Exporting, PhotoLibrary::Problem::None, {});
    m_look.start();
    m_control = m_library->exportOriginal(
        key, folder.toLocalFile(),
        // The library outlives its workers; this object may not.
        [self = QPointer<Exporter>(this), generation = m_generation](const elea::bridge::ExportResult &result) {
            if (self && self->m_generation == generation)
                self->setResult(result);
        });
}

void Exporter::cancel()
{
    if (m_control)
        (*m_control)->stop();
}

void Exporter::setResult(const elea::bridge::ExportResult &result)
{
    const PhotoLibrary::Problem problem = toProblem(result.error);
    if (problem == PhotoLibrary::Problem::None)
        setStatus(Status::Done, problem, toQString(result.path));
    else if (problem == PhotoLibrary::Problem::Cancelled)
        setStatus(Status::None, PhotoLibrary::Problem::None, {});
    else
        setStatus(Status::Failed, problem, {});
}

void Exporter::setWaiting(bool waiting)
{
    if (m_waiting == waiting)
        return;
    m_waiting = waiting;
    emit waitingChanged();
}

void Exporter::setStatus(Status status, PhotoLibrary::Problem problem, const QString &path)
{
    m_status = status;
    m_problem = problem;
    m_path = path;
    if (status != Status::Exporting) {
        m_look.stop();
        m_control.reset();
        setWaiting(false);
    }
    emit statusChanged();
}
