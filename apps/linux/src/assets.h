#pragma once

#include "photolibrary.h"
#include "thumbnailloader.h"

#include <QColor>
#include <QDate>
#include <QHash>
#include <QImage>
#include <QObject>
#include <QPointer>
#include <QtQml/qqmlregistration.h>

#include <memory>
#include <vector>

// The assets of one part of the library in display order, read from the local store and read
// again whenever it changes.
class Assets : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoLibrary *library READ library WRITE setLibrary NOTIFY libraryChanged)
    Q_PROPERTY(Scope scope READ scope WRITE setScope NOTIFY scopeChanged)
    // The collection, album, person, city, trip, memory or notice of the scope, the id of a search as ContentSearch has
    // it, or "waiting" or "refused" for files of guests.
    Q_PROPERTY(QString scopeId READ scopeId WRITE setScopeId NOTIFY scopeChanged)
    Q_PROPERTY(int count READ count NOTIFY reset)
    Q_PROPERTY(int videoCount READ videoCount NOTIFY reset)
    // Whether assets are ordered by when they were taken, or by when they came to belong to the collection of the scope;
    // sections need that.
    Q_PROPERTY(bool chronological READ chronological NOTIFY orderChanged)
    // How the album of the scope is shown; of no meaning for another scope.
    Q_PROPERTY(PhotoLibrary::AlbumOrder albumOrder READ albumOrder NOTIFY orderChanged)

public:
    // Notice: what one of the user's notices names that is still in the trash. Guests: what guests sent and the user has
    // yet to take in, each batch as a day of its own.
    enum class Scope {
        Library, Favorites, Collection, Archive, Trash, Album, Person, Place, Trip, Memory, Search, Notice, Hidden, Guests
    };
    Q_ENUM(Scope)

    // Granularity of dates and sections.
    enum class Span { Day, Month, Year };
    Q_ENUM(Span)

    explicit Assets(QObject *parent = nullptr);
    ~Assets() override;

    PhotoLibrary *library() const;
    void setLibrary(PhotoLibrary *library);
    Scope scope() const;
    void setScope(Scope scope);
    QString scopeId() const;
    void setScopeId(const QString &id);
    int count() const;
    int videoCount() const;
    bool chronological() const;
    PhotoLibrary::AlbumOrder albumOrder() const;

    // Replaces the assets; reload() calls it with what the store holds.
    void setRows(const rust::Vec<elea::bridge::AssetRow> &rows);
    void setAlbumOrder(PhotoLibrary::AlbumOrder order);
    // As setRows() took it.
    elea::bridge::AssetRow row(int index) const;

    Q_INVOKABLE qint64 assetKey(int index) const;
    // Days and months since 1970, in the local time where the asset was taken or, in collections that go by when it was
    // added or edited, in UTC as on the server.
    int dayKey(int index) const;
    int monthKey(int index) const;
    // Width divided by height.
    Q_INVOKABLE qreal aspectRatio(int index) const;
    Q_INVOKABLE QColor averageColor(int index) const;
    // Changes when the asset's thumbnails and preview do, so images of another version are stale.
    quint32 version(int index) const;
    Q_INVOKABLE bool isFavorite(int index) const;
    // A blurred stand-in, decoded on demand; null when the asset has none.
    QImage placeholder(int index) const;
    // Null without a library.
    virtual ThumbnailLoader *loader() const;

    Q_INVOKABLE int indexOfKey(qint64 key) const;
    Q_INVOKABLE bool isVideo(int index) const;
    Q_INVOKABLE bool isLivePhoto(int index) const;
    // Whether an edit made on Elea changes what it shows, drawn or not.
    Q_INVOKABLE bool isEdited(int index) const;
    // Whether the user sees it through the album of the scope alone: it is in none of their libraries.
    Q_INVOKABLE bool isAlbumOnly(int index) const;
    // Whether the user may take it out of the album of the scope.
    Q_INVOKABLE bool isRemovable(int index) const;
    // Whether its original may be saved: an album may keep what others added from being downloaded.
    Q_INVOKABLE bool isSavable(int index) const;
    // Whether it is in the trash, which the area of hidden photos shows among the others.
    Q_INVOKABLE bool isTrashed(int index) const;
    // Whether it is in the shared library of an Elea account.
    Q_INVOKABLE bool isShared(int index) const;
    // Photos in the stack the asset stands for; 0 when it stands for itself.
    Q_INVOKABLE int stackSize(int index) const;
    Q_INVOKABLE QString durationText(int index) const;
    Q_INVOKABLE QString dateText(int index, Assets::Span span) const;
    // The date with the weekday, "Saturday, 19 December 2026".
    Q_INVOKABLE QString longDateText(int index) const;
    // What stands over the month of the asset: "December 2026", or "Added in December 2026" where that is what counts.
    Q_INVOKABLE QString monthText(int index) const;
    // The day it is put on: "19 December", or "19 December 2025" outside the current year.
    Q_INVOKABLE QString dayText(int index) const;
    Q_INVOKABLE QString weekdayText(int index) const;
    Q_INVOKABLE QString timeText(int index) const;
    Q_INVOKABLE QString place(int index) const;
    // The places of the day, month or year of the asset, the most frequent first:
    // "Stuttgart, Esslingen and 3 more".
    Q_INVOKABLE QString placesText(int index, Assets::Span span) const;
    // Index of the first asset in the span of the asset, and how many share it.
    Q_INVOKABLE int sectionStart(int index, Assets::Span span) const;
    Q_INVOKABLE int sectionSize(int index, Assets::Span span) const;
    // The asset that stands for the span of the asset: a favourite if there is one, else the photo
    // in the middle; videos only when there is nothing else.
    Q_INVOKABLE int coverIndex(int index, Assets::Span span) const;
    // First asset of each month or year: [{index, count}], newest first.
    Q_INVOKABLE QVariantList sections(Assets::Span span) const;
    // The stack a photo is in, as shown here; no photos when it is shown on its own.
    virtual elea::bridge::Stack stackOf(qint64 key) const;
    // The assets with what else is shown here of the stacks they stand for.
    Q_INVOKABLE QList<qint64> withStacks(const QList<qint64> &keys) const;
    Q_INVOKABLE void reload();

signals:
    void libraryChanged();
    void scopeChanged();
    void orderChanged();
    // The album was asked for what is in it when the scope was set: None, or why that is not known.
    void albumRead(PhotoLibrary::Problem problem);
    // The assets were replaced; indices from before no longer apply.
    void reset();

protected:
    // Asks the library about assets without following its changes.
    void useLibrary(PhotoLibrary *library);

private:
    struct Asset
    {
        qint64 key;
        qint64 localTime; // seconds since 1970, the local wall clock read as UTC
        float ratio;
        QRgb color;
        quint32 flags;
        quint32 durationMs;
        quint32 version;
        int stack;
        int day;
        int month;
    };

    // What the time that puts an asset into a month says of it.
    enum class PlacedBy { Capture, Added, Edited };

    void changeScope();
    // Shows what is stored and, for an album or a person, fetches its members.
    void load();
    void closeAlbum();
    bool valid(int index) const;
    int spanKey(size_t index, Span span) const;
    // The day the timeline puts the asset on.
    QDate placedOn(int index) const;
    PlacedBy placedBy() const;
    elea::bridge::Scope bridgeScope() const;

    QPointer<PhotoLibrary> m_library;
    Scope m_scope = Scope::Library;
    QString m_scopeId;
    PhotoLibrary::AlbumOrder m_albumOrder = PhotoLibrary::AlbumOrder::Oldest;
    // The album the library keeps up to date for this; empty for none.
    QString m_openAlbum;
    std::vector<Asset> m_assets;
    int m_videoCount = 0;
    mutable QHash<qint64, QString> m_places;
    QHash<qint64, int> m_indexOfKey;
    std::unique_ptr<ThumbnailLoader> m_loader;
};
