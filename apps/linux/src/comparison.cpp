#include "comparison.h"

#include "fullpicture.h"
#include "photolibrary.h"

#include <unistd.h>

#include <algorithm>
#include <utility>

namespace {

constexpr qint64 kMostMemory = 800'000'000;
// How long the server's previews are.
constexpr qint64 kPreview = 2048;

// Four for each pixel, and a third of that for the smaller sizes.
qint64 bytesOf(qint64 pixels)
{
    return pixels * 16 / 3;
}

} // namespace

Comparison::Comparison(QObject *parent)
    : Assets(parent)
    , m_memory(memoryOf(qint64(sysconf(_SC_PHYS_PAGES)) * sysconf(_SC_PAGESIZE)))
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

QList<qint64> Comparison::full() const
{
    QList<qint64> candidates;
    QList<qint64> needs;
    qint64 previews = 0;
    for (const qint64 key : m_keys) {
        const int index = indexOfKey(key);
        if (index < 0)
            continue;
        const qreal aspect = std::max(0.01, aspectRatio(index));
        previews += bytesOf(qint64(kPreview * kPreview * std::min(aspect, 1 / aspect)));
        if (isAlbumOnly(index) || !m_shown.contains(key))
            continue;
        const QSize size = pixels(index);
        const qint64 most = FullPicture::MostPixels;
        candidates.append(key);
        needs.append(bytesOf(size.isEmpty() ? most : std::min(most, qint64(size.width()) * size.height())));
    }
    QList<qsizetype> recent;
    for (const qint64 key : QList<qint64>{m_focused} + m_recent) {
        if (const qsizetype place = candidates.indexOf(key); place >= 0)
            recent.append(place);
    }
    QList<qint64> full;
    for (const qsizetype place : atFullSize(needs, recent, m_memory - previews))
        full.append(candidates[place]);
    return full;
}

qint64 Comparison::memory() const
{
    return m_memory;
}

void Comparison::setMemory(qint64 memory)
{
    if (std::exchange(m_memory, memory) != memory)
        emit changed();
}

qint64 Comparison::memoryOf(qint64 physical)
{
    return std::clamp(physical / 8, qint64(0), kMostMemory);
}

QList<qsizetype> Comparison::atFullSize(const QList<qint64> &needs, const QList<qsizetype> &recent, qint64 most)
{
    QList<qsizetype> order = recent;
    for (qsizetype place = 0; place < needs.size(); ++place) {
        if (!recent.contains(place))
            order.append(place);
    }
    QList<qsizetype> full;
    qint64 taken = 0;
    for (const qsizetype place : std::as_const(order)) {
        taken += needs[place];
        if (!full.isEmpty() && taken > most)
            break;
        full.append(place);
    }
    return full;
}

qint64 Comparison::focused() const
{
    return m_focused;
}

int Comparison::stars(int index) const
{
    return m_stars.value(assetKey(index));
}

QSize Comparison::pixels(int index) const
{
    return m_pixels.value(assetKey(index));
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
    m_pixels.clear();
    for (const elea::bridge::AssetRow &row : rows) {
        try {
            if (!library())
                continue;
            m_stars.insert(row.key, library()->bridge().labels(row.key).stars);
            const elea::bridge::PhotoSize size = library()->bridge().photo_size(row.key);
            m_pixels.insert(row.key, {int(size.width), int(size.height)});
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
