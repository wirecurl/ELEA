#pragma once

#include "photolibrary.h"

#include <QObject>
#include <QPointer>
#include <QVariantList>
#include <QVariantMap>
#include <QtQml/qqmlregistration.h>

#include <functional>

// Whom an album is shared with, as the server says. Every change needs the server and ends in done() or failed().
class AlbumMembers : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoLibrary *library READ library WRITE setLibrary NOTIFY libraryChanged)
    // The id of the album this is about. What is known of another one is dropped.
    Q_PROPERTY(QString album READ album WRITE setAlbum NOTIFY albumChanged)
    // How the last load() went; the rest holds something only once it is Ready.
    Q_PROPERTY(Status status READ status NOTIFY changed)
    Q_PROPERTY(PhotoLibrary::Problem problem READ problem NOTIFY changed)
    // {name, isUser}
    Q_PROPERTY(QVariantMap owner READ owner NOTIFY changed)
    // [{id, name, isUser, canAdd, count}] by name; count is what they added, which leaves the album with them.
    Q_PROPERTY(QVariantList members READ members NOTIFY changed)
    Q_PROPERTY(bool allowsDownloads READ allowsDownloads NOTIFY changed)
    // Whether the user can share the album with more people.
    Q_PROPERTY(bool shareable READ shareable NOTIFY changed)
    // [{value, label}]: who does not see the album yet, as the last loadCandidates() found.
    Q_PROPERTY(QVariantList candidates READ candidates NOTIFY candidatesChanged)
    Q_PROPERTY(Status candidatesStatus READ candidatesStatus NOTIFY candidatesChanged)
    Q_PROPERTY(PhotoLibrary::Problem candidatesProblem READ candidatesProblem NOTIFY candidatesChanged)
    // A change is on its way; others wait for it.
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)

public:
    enum class Change { Share, SetRole, Unshare, AllowDownloads, Leave };
    Q_ENUM(Change)
    enum class Status { None, Asking, Ready, Failed };
    Q_ENUM(Status)

    explicit AlbumMembers(QObject *parent = nullptr);

    PhotoLibrary *library() const;
    void setLibrary(PhotoLibrary *library);
    QString album() const;
    void setAlbum(const QString &album);
    Status status() const;
    PhotoLibrary::Problem problem() const;
    QVariantMap owner() const;
    QVariantList members() const;
    bool allowsDownloads() const;
    bool shareable() const;
    QVariantList candidates() const;
    Status candidatesStatus() const;
    PhotoLibrary::Problem candidatesProblem() const;
    bool busy() const;

    Q_INVOKABLE void load();
    Q_INVOKABLE void loadCandidates();
    // A smart album goes on to show somebody new whatever matches it later, which the user has to have accepted.
    Q_INVOKABLE void share(const QString &user, bool canAdd, bool acceptsFuturePhotos);
    Q_INVOKABLE void setRole(const QString &user, bool canAdd);
    Q_INVOKABLE void unshare(const QString &user);
    Q_INVOKABLE void allowDownloads(bool allow);
    Q_INVOKABLE void leave();

    // What the library answered.
    void setSharing(const elea::bridge::AlbumSharing &sharing);
    void setCandidates(const elea::bridge::PeopleResult &result);

signals:
    void libraryChanged();
    void albumChanged();
    void changed();
    void candidatesChanged();
    void busyChanged();
    void done(AlbumMembers::Change change);
    void failed(PhotoLibrary::Problem problem, const QString &details);

private:
    using Call = std::function<elea::bridge::Outcome(const elea::bridge::Library &, rust::Str album)>;

    template <typename Ask, typename Take>
    void ask(Ask ask, Take take);
    void start(Change change, Call call);

    QPointer<PhotoLibrary> m_library;
    QString m_album;
    Status m_status = Status::None;
    PhotoLibrary::Problem m_problem = PhotoLibrary::Problem::None;
    QVariantMap m_owner;
    QVariantList m_members;
    bool m_allowsDownloads = false;
    bool m_shareable = false;
    QVariantList m_candidates;
    Status m_candidatesStatus = Status::None;
    PhotoLibrary::Problem m_candidatesProblem = PhotoLibrary::Problem::None;
    bool m_busy = false;
};
