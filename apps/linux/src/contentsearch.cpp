#include "contentsearch.h"

#include "collections.h"

#include <QLocale>
#include <QThreadPool>

#include <memory>

using namespace Qt::StringLiterals;

namespace {

ContentSearch::Pictures toPictures(elea::bridge::PictureSearch pictures)
{
    switch (pictures) {
    case elea::bridge::PictureSearch::Searched:
        return ContentSearch::Pictures::Searched;
    case elea::bridge::PictureSearch::Disabled:
        return ContentSearch::Pictures::Disabled;
    case elea::bridge::PictureSearch::NotReady:
        return ContentSearch::Pictures::NotReady;
    case elea::bridge::PictureSearch::Unavailable:
        return ContentSearch::Pictures::Unavailable;
    }
    Q_UNREACHABLE_RETURN(ContentSearch::Pictures::Searched);
}

QString sourceName(elea::bridge::FoundIn source)
{
    switch (source) {
    case elea::bridge::FoundIn::Caption:
        return ContentSearch::tr("Caption:");
    case elea::bridge::FoundIn::FileName:
        return ContentSearch::tr("File:");
    case elea::bridge::FoundIn::Photo:
        return ContentSearch::tr("Text:");
    case elea::bridge::FoundIn::Camera:
        return ContentSearch::tr("Camera:");
    case elea::bridge::FoundIn::Keyword:
        return ContentSearch::tr("Keyword:");
    }
    Q_UNREACHABLE_RETURN(QString());
}

// The rows one after the other, with the name of a source before its first one only.
QList<FoundPiece> toPieces(const rust::Vec<elea::bridge::FoundRow> &rows)
{
    QList<FoundPiece> pieces;
    for (size_t i = 0; i < rows.size(); ++i) {
        const bool named = i == 0 || rows[i - 1].source != rows[i].source;
        const QString between = i > 0 ? u"  ·  "_s : QString();
        pieces.append({named ? between + sourceName(rows[i].source) + u' ' : between, false});
        for (const elea::bridge::FoundPart &part : rows[i].parts)
            pieces.append({toQString(part.text), part.found});
    }
    pieces.removeIf([](const FoundPiece &piece) { return piece.text.isEmpty(); });
    return pieces;
}

} // namespace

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

QString ContentSearch::text() const
{
    return toQString(elea::bridge::search_with(toRust(m_query.toUtf8())).text);
}

QString ContentSearch::within() const
{
    return collectionName(toQString(elea::bridge::search_with(toRust(m_query.toUtf8())).collection));
}

QString ContentSearch::id(const QString &text, const QString &collection)
{
    const elea::bridge::PhotoSearch search{rust::String(text.toStdString()), rust::String(collection.toStdString())};
    return toQString(elea::bridge::search_id(search));
}

ContentSearch::Status ContentSearch::status() const
{
    return m_status;
}

PhotoLibrary::Problem ContentSearch::problem() const
{
    return m_problem;
}

ContentSearch::Pictures ContentSearch::pictures() const
{
    return m_pictures;
}

QList<FoundPiece> ContentSearch::noteOf(qint64 key) const
{
    return m_notes.value(key);
}

bool ContentSearch::hasNotes() const
{
    return !m_notes.isEmpty();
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
    m_notes.clear();
    m_pictures = Pictures::Searched;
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
        auto result = std::make_shared<elea::bridge::SearchResult>(bridge->search(text, code));
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, result, generation] {
                if (self && self->m_generation == generation)
                    self->setResult(*result);
            },
            Qt::QueuedConnection);
    });
}

void ContentSearch::setResult(const elea::bridge::SearchResult &result)
{
    m_notes.clear();
    for (const elea::bridge::FoundText &text : result.texts)
        m_notes.insert(text.key, toPieces(text.rows));
    m_pictures = toPictures(result.pictures);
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
