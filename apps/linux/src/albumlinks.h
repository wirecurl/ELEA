#pragma once

#include "photolibrary.h"

#include <QObject>
#include <QPointer>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

// The links that show an album of the user's to people without an account, as the server says. Nothing here works
// offline. A new or revoked link ends in created() or revoked(), else in failed().
class AlbumLinks : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    // Access and Status name their values in full: AlbumLinks.Access.View.
    Q_CLASSINFO("RegisterEnumClassesUnscoped", "false")
    Q_PROPERTY(PhotoLibrary *library MEMBER m_library)
    // The id of the album this is about. What is known of another one is dropped.
    Q_PROPERTY(QString album READ album WRITE setAlbum NOTIFY albumChanged)
    // How the last load() went; the rest holds something only once it is Ready.
    Q_PROPERTY(Status status READ status NOTIFY changed)
    Q_PROPERTY(PhotoLibrary::Problem problem READ problem NOTIFY changed)
    // [{id, label, created, expires, expired, password, downloads, originals, access}], the newest first. label may be
    // empty, created and expires are days as text, and expires is empty for a link that always works.
    Q_PROPERTY(QVariantList links READ links NOTIFY changed)
    // Whether the user can make more links.
    Q_PROPERTY(bool shareable READ shareable NOTIFY changed)
    // Something was asked for and is on its way; the next waits for it.
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)
    // Of the link just made, until forgetAddress(). The server never tells it again.
    Q_PROPERTY(QString address READ address NOTIFY addressChanged)

public:
    enum class Status { None, Asking, Ready, Failed };
    Q_ENUM(Status)
    enum class Access { View, ViewAndAdd, Add };
    Q_ENUM(Access)

    explicit AlbumLinks(QObject *parent = nullptr);

    QString album() const;
    void setAlbum(const QString &album);
    Status status() const;
    PhotoLibrary::Problem problem() const;
    QVariantList links() const;
    bool shareable() const;
    bool busy() const;
    QString address() const;

    Q_INVOKABLE void load();
    // The link works until `lastDay`, an ISO date, ends here; label, day and password are empty for none.
    // Without `originals` downloads tell no place; only for a library that choosesLinkFiles.
    Q_INVOKABLE void create(const QString &label, const QString &lastDay, const QString &password, bool allowDownloads,
                            bool originals, bool acceptsFuturePhotos);
    Q_INVOKABLE void revoke(const QString &link);
    Q_INVOKABLE void copyAddress() const;
    Q_INVOKABLE void forgetAddress();
    // As the server counts it, which takes 10 to 1024.
    Q_INVOKABLE static int passwordLength(const QString &password);
    // A day of the calendar here as text.
    Q_INVOKABLE static QString dayText(const QString &day);

    // What create() asks for.
    static elea::bridge::NewAlbumLink newLink(const QString &label, const QString &lastDay, const QString &password,
                                              bool allowDownloads, bool originals, bool acceptsFuturePhotos);
    // What the library answered.
    void setLinks(const elea::bridge::AlbumLinksResult &result);
    void setCreated(const elea::bridge::CreatedLink &created);

signals:
    void albumChanged();
    void changed();
    void busyChanged();
    void addressChanged();
    void created();
    void revoked();
    void failed(PhotoLibrary::Problem problem, const QString &details);

private:
    template <typename Call, typename Done>
    void start(Call call, Done done);

    QPointer<PhotoLibrary> m_library;
    QString m_album;
    Status m_status = Status::None;
    PhotoLibrary::Problem m_problem = PhotoLibrary::Problem::None;
    QVariantList m_links;
    bool m_shareable = false;
    bool m_busy = false;
    QString m_address;
};
