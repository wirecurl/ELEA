#pragma once

#include "photolibrary.h"

#include <QObject>
#include <QPointer>
#include <QtQml/qqmlregistration.h>

// Asks the server for photos matching a description. The results land in the store and are
// read with the search scope of Assets.
class ContentSearch : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    // QML takes in the enums of PhotoLibrary with its properties here, whose value names clash without their enum.
    Q_CLASSINFO("RegisterEnumClassesUnscoped", "false")
    Q_PROPERTY(PhotoLibrary *library READ library WRITE setLibrary NOTIFY libraryChanged)
    // Searched as soon as it is set; empty for none.
    Q_PROPERTY(QString query READ query WRITE setQuery NOTIFY queryChanged)
    Q_PROPERTY(Status status READ status NOTIFY statusChanged)
    Q_PROPERTY(PhotoLibrary::Problem problem READ problem NOTIFY statusChanged)

public:
    enum class Status { None, Searching, Ready, Failed };
    Q_ENUM(Status)

    explicit ContentSearch(QObject *parent = nullptr);

    PhotoLibrary *library() const;
    void setLibrary(PhotoLibrary *library);
    QString query() const;
    void setQuery(const QString &query);
    Status status() const;
    PhotoLibrary::Problem problem() const;

    // Takes the answer of the search the status refers to; fetch() calls it.
    void setResult(const elea::bridge::Outcome &result);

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
    // Answers to an earlier query are dropped.
    quint64 m_generation = 0;
};
