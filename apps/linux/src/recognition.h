#pragma once

#include "photolibrary.h"

#include <QObject>
#include <QPointer>
#include <QStringList>
#include <QTimer>
#include <QtQml/qqmlregistration.h>

#include <optional>

// How far the server is with recognising what the photos show that the timelines take in. It is asked while somebody
// looks at a page of it, again and again until it is done.
class Recognition : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoLibrary *library READ library WRITE setLibrary NOTIFY libraryChanged)
    // Whether to ask.
    Q_PROPERTY(bool active READ active WRITE setActive NOTIFY activeChanged)
    // The collection it is about; empty for all of them.
    Q_PROPERTY(QString collection READ collection WRITE setCollection NOTIFY collectionChanged)
    // Whether more may be found among photos the server has not looked at.
    Q_PROPERTY(bool unfinished READ isUnfinished NOTIFY changed)
    // Why there may be more than is shown, or will be nothing new; none once every photo was looked at. That the server
    // cannot be reached is not among them, as the pages say it anyway.
    Q_PROPERTY(QStringList notes READ notes NOTIFY changed)
    // What it means that the collection has no photos.
    Q_PROPERTY(Emptiness emptiness READ emptiness NOTIFY changed)

public:
    // The library is still fetching what belongs there, the server has not yet said whether it looked at every photo,
    // more may be found, or it is empty.
    enum class Emptiness { Fetching, Asking, SoFar, Certain };
    Q_ENUM(Emptiness)

    explicit Recognition(QObject *parent = nullptr);

    PhotoLibrary *library() const;
    void setLibrary(PhotoLibrary *library);
    bool active() const;
    void setActive(bool active);
    QString collection() const;
    void setCollection(const QString &collection);
    bool isUnfinished() const;
    QStringList notes() const;
    Emptiness emptiness() const;

    // Takes an answer of the server; ask() calls it.
    void setProgress(const elea::bridge::CollectionProgress &progress);

signals:
    void libraryChanged();
    void activeChanged();
    void collectionChanged();
    void changed();

private:
    // Whether the server has a part in what the collection holds.
    bool isConcerned() const;
    bool concernsContents() const;
    bool concernsCodes() const;
    void ask();
    void forget();

    QPointer<PhotoLibrary> m_library;
    bool m_active = false;
    QString m_collection;
    std::optional<elea::bridge::CollectionProgress> m_progress;
    // Why it could not be told, as long as it never was.
    PhotoLibrary::Problem m_problem = PhotoLibrary::Problem::None;
    QTimer m_again;
    // Answers to what was asked before are dropped.
    quint64 m_generation = 0;
};
