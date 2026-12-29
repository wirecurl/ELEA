#pragma once

#include "photolibrary.h"

#include <QObject>
#include <QPointer>
#include <QVariantList>
#include <QVariantMap>
#include <QtQml/qqmlregistration.h>

#include <optional>

struct LinkDraft;

// The links that open an album of the user's to people without an account, as the server says. Nothing here works
// offline. What is asked for ends in created(), saved() or revoked(), else in failed().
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
    // [{id, label, created, expires, lastDay, expired, password, downloads, originals, access}], the newest first. label
    // may be empty, created and expires are days as text and lastDay is an ISO date; expires and lastDay are empty for a
    // link that always works.
    Q_PROPERTY(QVariantList links READ links NOTIFY changed)
    // Whether the user can make more links.
    Q_PROPERTY(bool shareable READ shareable NOTIFY changed)
    // Whether the server is known to let nobody add through a link.
    Q_PROPERTY(bool refusesGuests READ refusesGuests NOTIFY changed)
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
    bool refusesGuests() const;
    bool busy() const;
    QString address() const;

    Q_INVOKABLE void load();
    Q_INVOKABLE void create(const LinkDraft &draft, bool acceptsFuturePhotos);
    // `link` is one of `links` as it was when the user began, so that only what they changed goes to the server; that is
    // not asked when nothing did.
    Q_INVOKABLE void change(const QVariantMap &link, const LinkDraft &draft);
    Q_INVOKABLE void revoke(const QString &link);
    Q_INVOKABLE void copyAddress() const;
    Q_INVOKABLE void forgetAddress();
    // As the server counts it, which takes 10 to 1024.
    Q_INVOKABLE static int passwordLength(const QString &password);
    // A day of the calendar here as text.
    Q_INVOKABLE static QString dayText(const QString &day);

    // What create() asks for.
    static elea::bridge::NewAlbumLink newLink(const LinkDraft &draft, bool acceptsFuturePhotos);
    // What change() asks for, if anything.
    static std::optional<elea::bridge::AlbumLinkChange> changeOf(const QVariantMap &link, const LinkDraft &draft);
    // What the library answered.
    void setLinks(const elea::bridge::AlbumLinksResult &result);
    void setCreated(const elea::bridge::CreatedLink &created);

signals:
    void albumChanged();
    void changed();
    void busyChanged();
    void addressChanged();
    void created();
    void saved();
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
    bool m_refusesGuests = false;
    bool m_busy = false;
    QString m_address;
};

// What the user fills in for a link.
struct LinkDraft {
    Q_GADGET
    QML_VALUE_TYPE(linkDraft)
    QML_STRUCTURED_VALUE
    Q_PROPERTY(QString label MEMBER label)
    // An ISO date: the link works until that day ends here. Empty for one that always works.
    Q_PROPERTY(QString lastDay MEMBER lastDay)
    Q_PROPERTY(bool isProtected MEMBER isProtected)
    // Empty for the password a link has already, which nobody can look up.
    Q_PROPERTY(QString password MEMBER password)
    Q_PROPERTY(bool downloads MEMBER downloads)
    // Without them downloads tell no place. A library that does not choosesLinkFiles knows nothing else.
    Q_PROPERTY(bool originals MEMBER originals)
    Q_PROPERTY(AlbumLinks::Access access MEMBER access)

public:
    QString label;
    QString lastDay;
    bool isProtected = false;
    QString password;
    bool downloads = false;
    bool originals = false;
    AlbumLinks::Access access = AlbumLinks::Access::View;
};
