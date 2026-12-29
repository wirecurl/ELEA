#include "comparison.h"

#include "photolibrary.h"

#include <algorithm>
#include <utility>

Comparison::Comparison(QObject *parent)
    : Assets(parent)
{
    connect(this, &Assets::reset, this, &Comparison::follow);
}

QList<qint64> Comparison::keys() const
{
    return m_keys;
}

QList<qint64> Comparison::shown() const
{
    return m_shown;
}

QList<qint64> Comparison::out() const
{
    QList<qint64> out;
    std::ranges::copy_if(m_out, std::back_inserter(out), [this](qint64 key) { return indexOfKey(key) >= 0; });
    return out;
}

qint64 Comparison::focused() const
{
    return m_focused;
}

int Comparison::stars(int index) const
{
    return m_stars.value(assetKey(index));
}

QList<qint64> Comparison::recent() const
{
    return m_recent;
}

QSizeF Comparison::room() const
{
    return m_room;
}

void Comparison::setRoom(QSizeF room)
{
    if (std::exchange(m_room, room) == room)
        return;
    arrange();
}

qreal Comparison::gap() const
{
    return m_gap;
}

void Comparison::setGap(qreal gap)
{
    if (std::exchange(m_gap, gap) == gap)
        return;
    arrange();
}

QSizeF Comparison::pane() const
{
    return m_arrangement.pane;
}

int Comparison::columns() const
{
    return m_arrangement.columns;
}

qreal Comparison::zoom() const
{
    return m_view.scale;
}

QPointF Comparison::centre() const
{
    return m_view.centre;
}

void Comparison::start(Assets *view, const QList<qint64> &keys)
{
    if (library())
        library()->disconnect(this);
    useLibrary(view->library());
    if (library())
        connect(library(), &PhotoLibrary::changed, this, &Comparison::reread);

    rust::Vec<elea::bridge::AssetRow> rows;
    QHash<qint64, elea::bridge::AssetRow> stacked;
    for (const qint64 key : keys) {
        if (const int index = view->indexOfKey(key); index >= 0) {
            rows.push_back(view->row(index));
            continue;
        }
        if (!stacked.contains(key)) {
            for (const elea::bridge::AssetRow &row : view->stackOf(key).photos)
                stacked.insert(row.key, row);
        }
        if (const auto row = stacked.constFind(key); row != stacked.cend())
            rows.push_back(*row);
    }
    m_keys.clear();
    for (const elea::bridge::AssetRow &row : rows)
        m_keys.append(row.key);
    m_out.clear();
    m_recent.clear();
    m_shown = m_keys;
    m_focusedAt = 0;
    m_focused = m_keys.value(0, -1);
    setView({});
    show(rows);
    emit keysChanged();
}

void Comparison::focusOn(qint64 key)
{
    const qsizetype index = m_shown.indexOf(key);
    if (index < 0 || key == m_focused)
        return;
    m_recent.removeOne(m_focused);
    m_recent.prepend(m_focused);
    m_focused = key;
    m_focusedAt = int(index);
    emit changed();
}

void Comparison::takeOut(qint64 key)
{
    if (m_shown.size() < 2 || !m_shown.contains(key))
        return;
    m_out.append(key);
    follow();
}

void Comparison::bringBack(qint64 key)
{
    if (indexOfKey(key) < 0 || !m_out.removeOne(key))
        return;
    follow();
    focusOn(key);
}

void Comparison::step(int columns, int rows)
{
    if (!m_shown.isEmpty())
        focusOn(m_shown[indexAfter(m_focusedAt, int(m_shown.size()), m_arrangement.columns, columns, rows)]);
}

int Comparison::indexAfter(int index, int count, int columns, int across, int down)
{
    const int target = index + across + down * columns;
    if (target < 0)
        return index;
    if (target < count)
        return target;
    // From the row above a shorter last one, down leads to its end.
    return index / columns < (count - 1) / columns ? count - 1 : index;
}

void Comparison::zoomBy(qreal factor, QPointF at, qreal aspect)
{
    setView(m_view.within(pane(), aspect).zoomed(pane(), aspect, factor, at));
}

void Comparison::moveBy(QPointF by, qreal aspect)
{
    setView(m_view.within(pane(), aspect).moved(pane(), aspect, by));
}

void Comparison::fit()
{
    setView({});
}

QRectF Comparison::placed(qreal aspect, qreal zoom, QPointF centre, QSizeF pane)
{
    return ComparedView{zoom, centre}.placed(pane, aspect);
}

// What is beside each other after something was taken out or back, or after the library changed.
void Comparison::follow()
{
    QList<qint64> shown;
    std::ranges::copy_if(m_keys, std::back_inserter(shown),
                         [this](qint64 key) { return !m_out.contains(key) && indexOfKey(key) >= 0; });
    const auto gone = std::ranges::count_if(m_shown, [this](qint64 key) { return indexOfKey(key) < 0; });
    m_shown = shown;
    if (!shown.contains(m_focused))
        m_focused = shown.value(std::min(qsizetype(m_focusedAt), shown.size() - 1), -1);
    m_focusedAt = std::max(0, int(shown.indexOf(m_focused)));
    arrange();
    emit changed();
    if (gone > 0)
        emit lost(int(gone));
}

void Comparison::arrange()
{
    QList<qreal> aspects;
    for (const qint64 key : std::as_const(m_shown))
        aspects.append(aspectRatio(indexOfKey(key)));
    m_arrangement = Arrangement::of(m_room, aspects, m_gap);
    emit arranged();
}

void Comparison::reread()
{
    try {
        show(library()->bridge().assets(toRust(toKeys(m_keys))));
    } catch (const rust::Error &) {
        // The store is unreadable; the photos stay as they were.
    }
}

void Comparison::show(const rust::Vec<elea::bridge::AssetRow> &rows)
{
    m_stars.clear();
    for (const elea::bridge::AssetRow &row : rows) {
        try {
            if (library())
                m_stars.insert(row.key, library()->bridge().labels(row.key).stars);
        } catch (const rust::Error &) {
            // As above; the photo shows without them.
        }
    }
    setRows(rows);
}

void Comparison::setView(const ComparedView &view)
{
    if (std::exchange(m_view, view) == view)
        return;
    emit viewChanged();
}
