#pragma once

#include "assets.h"

#include <QList>
#include <QObject>
#include <QPointer>
#include <QSet>
#include <QtQml/qqmlregistration.h>

// The assets picked for an action, by key, so they stay picked when the assets are read again.
// Assets that leave drop out.
class Selection : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(Assets *assets READ assets WRITE setAssets NOTIFY assetsChanged)
    // While active a click picks a photo instead of opening it.
    Q_PROPERTY(bool active READ active WRITE setActive NOTIFY activeChanged)
    Q_PROPERTY(int count READ count NOTIFY changed)
    // Whether every picked asset is a favourite.
    Q_PROPERTY(bool allFavorite READ allFavorite NOTIFY changed)
    // Whether the user sees some of them through an album alone, so that nothing of them can be changed.
    Q_PROPERTY(bool anyAlbumOnly READ anyAlbumOnly NOTIFY changed)
    // Whether that is so for all of them; false without any.
    Q_PROPERTY(bool allAlbumOnly READ allAlbumOnly NOTIFY changed)
    // Whether the user may take all of them out of the album.
    Q_PROPERTY(bool allRemovable READ allRemovable NOTIFY changed)
    // Whether all of them are in the trash.
    Q_PROPERTY(bool allTrashed READ allTrashed NOTIFY changed)

public:
    explicit Selection(QObject *parent = nullptr);

    Assets *assets() const;
    void setAssets(Assets *assets);
    bool active() const;
    // Leaving the selection drops what was picked.
    void setActive(bool active);
    int count() const;
    bool allFavorite() const;
    bool anyAlbumOnly() const;
    bool allAlbumOnly() const;
    bool allRemovable() const;
    bool allTrashed() const;
    Q_INVOKABLE bool contains(qint64 key) const;

    // In display order.
    Q_INVOKABLE QList<qint64> keys() const;
    // Picks or drops one asset; it becomes where extend() starts.
    Q_INVOKABLE void toggle(int index);
    // Picks everything between the asset last toggled, or `from` when none was, and this one.
    Q_INVOKABLE void extend(int index, int from = -1);
    Q_INVOKABLE void selectAll();
    // Picks `count` assets from the first on, or drops them when all of them are picked already.
    Q_INVOKABLE void toggleAll(int first, int count);
    Q_INVOKABLE void clear();

    // Sweeping across photos: everything between the photo it began on and the one it reached is
    // picked, or dropped if it began on a picked photo; what lies outside stays as it was.
    void beginSweep(int from);
    void sweepTo(int index);

signals:
    void assetsChanged();
    void activeChanged();
    void changed();

private:
    bool all(bool (Assets::*trait)(int) const) const;
    void prune();
    void replace(QSet<qint64> keys);

    QPointer<Assets> m_assets;
    bool m_active = false;
    QSet<qint64> m_keys;
    qint64 m_anchor = -1;
    QSet<qint64> m_sweepBase;
    qint64 m_sweepFrom = -1;
    bool m_sweepPicks = true;
};
