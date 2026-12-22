#include "exporter.h"

#include <QFileInfo>
#include <QThreadPool>

#include <memory>

Exporter::Exporter(QObject *parent)
    : QObject(parent)
{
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
    const elea::bridge::Library *bridge = &m_library->bridge();
    PhotoLibrary *library = m_library;
    QPointer<Exporter> self(this);
    const quint64 generation = m_generation;
    const std::string directory = folder.toLocalFile().toStdString();
    library->workers().start([bridge, library, self, generation, key, directory] {
        auto result = std::make_shared<elea::bridge::ExportResult>(bridge->export_original(key, directory));
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, result, generation] {
                if (self && self->m_generation == generation)
                    self->setResult(*result);
            },
            Qt::QueuedConnection);
    });
}

void Exporter::setResult(const elea::bridge::ExportResult &result)
{
    const PhotoLibrary::Problem problem = toProblem(result.error);
    if (problem == PhotoLibrary::Problem::None)
        setStatus(Status::Done, problem, toQString(result.path));
    else
        setStatus(Status::Failed, problem, {});
}

void Exporter::setStatus(Status status, PhotoLibrary::Problem problem, const QString &path)
{
    m_status = status;
    m_problem = problem;
    m_path = path;
    emit statusChanged();
}
