#include "contentsearch.h"

#include <QLocale>
#include <QThreadPool>

#include <memory>

using namespace Qt::StringLiterals;

ContentSearch::ContentSearch(QObject *parent)
    : QObject(parent)
{
}

PhotoLibrary *ContentSearch::library() const
{
    return m_library;
}

void ContentSearch::setLibrary(PhotoLibrary *library)
{
    if (m_library == library)
        return;
    m_library = library;
    emit libraryChanged();
    fetch();
}

QString ContentSearch::query() const
{
    return m_query;
}

void ContentSearch::setQuery(const QString &query)
{
    if (m_query == query)
        return;
    m_query = query;
    emit queryChanged();
    fetch();
}

ContentSearch::Status ContentSearch::status() const
{
    return m_status;
}

PhotoLibrary::Problem ContentSearch::problem() const
{
    return m_problem;
}

QString ContentSearch::language()
{
    const QLocale::Language language = QLocale().language();
    const QString code = QLocale::languageToCode(language, QLocale::ISO639Part1);
    return language == QLocale::C || code.isEmpty() ? u"en"_s : code;
}

void ContentSearch::fetch()
{
    ++m_generation;
    const QString query = m_query.trimmed();
    if (!m_library || query.isEmpty()) {
        setStatus(Status::None, PhotoLibrary::Problem::None);
        return;
    }
    setStatus(Status::Searching, PhotoLibrary::Problem::None);
    const elea::bridge::Library *bridge = &m_library->bridge();
    PhotoLibrary *library = m_library;
    QPointer<ContentSearch> self(this);
    const quint64 generation = m_generation;
    const std::string text = query.toStdString();
    const std::string code = language().toStdString();
    library->workers().start([bridge, library, self, generation, text, code] {
        auto result = std::make_shared<elea::bridge::Outcome>(bridge->search(text, code));
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, result, generation] {
                if (self && self->m_generation == generation)
                    self->setResult(*result);
            },
            Qt::QueuedConnection);
    });
}

void ContentSearch::setResult(const elea::bridge::Outcome &result)
{
    const PhotoLibrary::Problem problem = toProblem(result.error);
    setStatus(problem == PhotoLibrary::Problem::None ? Status::Ready : Status::Failed, problem);
    if (m_status == Status::Ready)
        emit found();
}

void ContentSearch::setStatus(Status status, PhotoLibrary::Problem problem)
{
    if (m_status == status && m_problem == problem)
        return;
    m_status = status;
    m_problem = problem;
    emit statusChanged();
}
