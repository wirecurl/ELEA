#pragma once

#include "photolibrary.h"

#include <QHash>
#include <QList>
#include <QObject>
#include <QPointer>
#include <QtQml/qqmlregistration.h>

// A piece of the text a photo was found by, and whether it is what was looked for.
struct FoundPiece
{
    QString text;
    bool found = false;
    bool operator==(const FoundPiece &) const = default;
};

// Asks the server for photos matching a description. The results land in the store and are
// read with the search scope of Assets.
class ContentSearch : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    // QML takes in the enums of PhotoLibrary with its properties here, whose value names clash without their enum.
    Q_CLASSINFO("RegisterEnumClassesUnscoped", "false")
    Q_PROPERTY(PhotoLibrary *library READ library WRITE setLibrary NOTIFY libraryChanged)
    // The id() of a search, which starts as soon as it is set; empty for none.
    Q_PROPERTY(QString query READ query WRITE setQuery NOTIFY queryChanged)
    // What it looks for, and the name of the collection it stays within; empty for everything.
    Q_PROPERTY(QString text READ text NOTIFY queryChanged)
    Q_PROPERTY(QString within READ within NOTIFY queryChanged)
    Q_PROPERTY(Status status READ status NOTIFY statusChanged)
    Q_PROPERTY(PhotoLibrary::Problem problem READ problem NOTIFY statusChanged)
    // Whether what the photos show was searched, or why only their texts were.
    Q_PROPERTY(Pictures pictures READ pictures NOTIFY statusChanged)

public:
    enum class Status { None, Searching, Ready, Failed };
    Q_ENUM(Status)
    enum class Pictures { Searched, Disabled, NotReady, Unavailable };
    Q_ENUM(Pictures)

    explicit ContentSearch(QObject *parent = nullptr);

    PhotoLibrary *library() const;
    void setLibrary(PhotoLibrary *library);
    QString query() const;
    void setQuery(const QString &query);
    QString text() const;
    QString within() const;
    // Of a text, within the collection with this id unless it is empty.
    Q_INVOKABLE static QString id(const QString &text, const QString &collection);
    Status status() const;
    PhotoLibrary::Problem problem() const;
    Pictures pictures() const;
    // By which text the photo was found and where that is from; empty when it was by what it shows.
    QList<FoundPiece> noteOf(qint64 key) const;
    bool hasNotes() const;

    // Takes the answer of the search the status refers to; fetch() calls it.
    void setResult(const elea::bridge::SearchResult &result);

    // The language of the user interface as an ISO 639-1 code, which the server's model may use.
    static QString language();

signals:
    void libraryChanged();
    void queryChanged();
    void statusChanged();
    // The results of the query are in the store.
    void found();

private:
    void fetch();
    void setStatus(Status status, PhotoLibrary::Problem problem);

    QPointer<PhotoLibrary> m_library;
    QString m_query;
    Status m_status = Status::None;
    PhotoLibrary::Problem m_problem = PhotoLibrary::Problem::None;
    Pictures m_pictures = Pictures::Searched;
    QHash<qint64, QList<FoundPiece>> m_notes;
    // Answers to an earlier query are dropped.
    quint64 m_generation = 0;
};
