#include "selection.h"

#include <algorithm>

Selection::Selection(QObject *parent)
    : QObject(parent)
{
}

Assets *Selection::assets() const
{
    return m_assets;
}

void Selection::setAssets(Assets *assets)
{
    if (m_assets == assets)
        return;
    if (m_assets)
        disconnect(m_assets, nullptr, this, nullptr);
    m_assets = assets;
    if (m_assets)
        connect(m_assets, &Assets::reset, this, &Selection::prune);
    emit assetsChanged();
    prune();
}

bool Selection::active() const
{
    return m_active;
}

void Selection::setActive(bool active)
{
    if (m_active == active)
        return;
    m_active = active;
    emit activeChanged();
    if (!active)
        clear();
}

int Selection::count() const
{
    return int(m_keys.size());
}

bool Selection::all(bool (Assets::*trait)(int) const) const
{
    if (!m_assets || m_keys.isEmpty())
        return false;
    return std::ranges::all_of(m_keys, [this, trait](qint64 key) { return (m_assets->*trait)(m_assets->indexOfKey(key)); });
}

bool Selection::allFavorite() const
{
    return all(&Assets::isFavorite);
}

bool Selection::anyAlbumOnly() const
{
    return m_assets
        && std::ranges::any_of(m_keys, [this](qint64 key) { return m_assets->isAlbumOnly(m_assets->indexOfKey(key)); });
}

bool Selection::allAlbumOnly() const
{
    return all(&Assets::isAlbumOnly);
}

bool Selection::allRemovable() const
{
    return all(&Assets::isRemovable);
}

bool Selection::allTrashed() const
{
    return all(&Assets::isTrashed);
}

bool Selection::contains(qint64 key) const
{
    return m_keys.contains(key);
}

QList<qint64> Selection::keys() const
{
    QList<int> indices;
    indices.reserve(m_keys.size());
    for (const qint64 key : m_keys) {
        if (const int index = m_assets ? m_assets->indexOfKey(key) : -1; index >= 0)
            indices.append(index);
    }
    std::sort(indices.begin(), indices.end());
    QList<qint64> keys;
    keys.reserve(indices.size());
    for (const int index : indices)
        keys.append(m_assets->assetKey(index));
    return keys;
}

void Selection::toggle(int index)
{
    const qint64 key = m_assets ? m_assets->assetKey(index) : -1;
    if (key < 0)
        return;
    QSet<qint64> keys = m_keys;
    if (!keys.remove(key))
        keys.insert(key);
    m_anchor = key;
    setActive(true);
    replace(std::move(keys));
}

void Selection::extend(int index, int from)
{
    if (!m_assets || m_assets->assetKey(index) < 0)
        return;
    int anchor = m_assets->indexOfKey(m_anchor);
    if (anchor < 0 && m_assets->assetKey(from) >= 0) {
        anchor = from;
        m_anchor = m_assets->assetKey(from);
    }
    if (anchor < 0) {
        toggle(index);
        return;
    }
    QSet<qint64> keys = m_keys;
    for (int i = std::min(anchor, index); i <= std::max(anchor, index); ++i)
        keys.insert(m_assets->assetKey(i));
    setActive(true);
    replace(std::move(keys));
}

void Selection::selectAll()
{
    if (!m_assets)
        return;
    QSet<qint64> keys;
    keys.reserve(m_assets->count());
    for (int i = 0; i < m_assets->count(); ++i)
        keys.insert(m_assets->assetKey(i));
    setActive(true);
    replace(std::move(keys));
}

void Selection::toggleAll(int first, int count)
{
    QSet<qint64> some;
    for (int i = first; m_assets && i < first + count; ++i) {
        if (const qint64 key = m_assets->assetKey(i); key >= 0)
            some.insert(key);
    }
    if (some.isEmpty())
        return;
    setActive(true);
    replace(m_keys.contains(some) ? m_keys - some : m_keys + some);
}

void Selection::clear()
{
    m_anchor = -1;
    replace({});
}

void Selection::beginSweep(int from)
{
    const qint64 key = m_assets ? m_assets->assetKey(from) : -1;
    if (key < 0)
        return;
    m_sweepBase = m_keys;
    m_sweepFrom = key;
    m_sweepPicks = !m_keys.contains(key);
    m_anchor = key;
    setActive(true);
    sweepTo(from);
}

void Selection::sweepTo(int index)
{
    const int from = m_assets ? m_assets->indexOfKey(m_sweepFrom) : -1;
    if (from < 0 || m_assets->assetKey(index) < 0)
        return;
    QSet<qint64> keys = m_sweepBase;
    for (int i = std::min(from, index); i <= std::max(from, index); ++i) {
        if (m_sweepPicks)
            keys.insert(m_assets->assetKey(i));
        else
            keys.remove(m_assets->assetKey(i));
    }
    replace(std::move(keys));
}

void Selection::prune()
{
    if (m_keys.isEmpty())
        return;
    QSet<qint64> keys;
    for (const qint64 key : std::as_const(m_keys)) {
        if (m_assets && m_assets->indexOfKey(key) >= 0)
            keys.insert(key);
    }
    m_keys = std::move(keys);
    // Emitted even when the keys stay: what they are, such as favourites, may have changed.
    emit changed();
}

void Selection::replace(QSet<qint64> keys)
{
    if (keys == m_keys)
        return;
    m_keys = std::move(keys);
    emit changed();
}
