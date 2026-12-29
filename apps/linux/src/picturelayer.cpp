#include "picturelayer.h"

#include <QLineF>
#include <QQuickWindow>
#include <QSGImageNode>

#include <algorithm>
#include <array>
#include <memory>
#include <tuple>
#include <utility>
#include <vector>

namespace {

constexpr int kTile = 512;
// How long the smaller picture is that is always there as a whole, below what is still missing.
constexpr int kWhole = 1024;

// A tile of one of the sizes of a picture.
struct Part
{
    qsizetype level;
    QRect pixels;
    // Its place in the item.
    QRectF place;

    // With a pixel of the ones beside it, or they would not run into each other.
    QRect withBorder(QSize size) const { return pixels.adjusted(-1, -1, 1, 1).intersected(QRect(QPoint(), size)); }
    qint64 bytes(QSize size) const
    {
        const QRect part = withBorder(size);
        return qint64(part.width()) * part.height() * 4;
    }
};

QRectF placeOf(const QRectF &part, const QRectF &rect)
{
    return {rect.x() + part.x() * rect.width(), rect.y() + part.y() * rect.height(), part.width() * rect.width(),
            part.height() * rect.height()};
}

QRectF shareOf(const QRect &pixels, QSize size)
{
    return {qreal(pixels.x()) / size.width(), qreal(pixels.y()) / size.height(), qreal(pixels.width()) / size.width(),
            qreal(pixels.height()) / size.height()};
}

// Not plain nodes: below one of those the software renderer loses the place of what is added later.
class TilesNode final : public QSGTransformNode
{
public:
    TilesNode(QQuickWindow *window, std::shared_ptr<TileUploads> uploads)
        : m_window(window)
        , m_uploads(std::move(uploads))
    {
        for (QSGTransformNode &group : m_groups) {
            group.setFlag(QSGNode::OwnedByParent, false);
            appendChildNode(&group);
        }
    }

    ~TilesNode() override { m_uploads->drop(m_held); }

    // Whether more of it is to be brought with the next frame.
    bool show(const QList<QImage> &levels, const QRectF &rect, const QRectF &seen, qreal devicePixels, qint64 budget)
    {
        qsizetype sharp = levelFor(levels, rect.size() * devicePixels);
        const qsizetype whole = std::max(wholeLevel(levels), sharp);
        std::vector<Part> below = partsOf(levels, whole, rect, rect);
        if (bytesOf(below, levels) > budget)
            below = partsOf(levels, whole, rect, seen);
        const qint64 spare = budget - bytesOf(below, levels);
        std::vector<Part> above = partsOf(levels, sharp, rect, seen);
        while (sharp < whole && bytesOf(above, levels) > spare)
            above = partsOf(levels, ++sharp, rect, seen);
        std::ranges::sort(above, {}, [&](const Part &part) { return distance(part.place, seen); });

        const qint64 wholeKey = levels[whole].cacheKey();
        const qint64 sharpKey = levels[sharp].cacheKey();
        for (Tile &tile : m_tiles) {
            tile.place = placeOf(tile.share, rect);
            tile.node->setRect(tile.place);
            put(tile, tile.source == sharpKey ? Group::Sharp : tile.source == wholeKey ? Group::Whole : Group::Before);
        }

        for (const auto &[parts, group] : {std::pair{&below, Group::Whole}, std::pair{&above, Group::Sharp}}) {
            for (const Part &part : *parts) {
                if (isThere(levels[part.level], part))
                    continue;
                if (!m_uploads->isOpen())
                    return true;
                if (!makeRoom(part.bytes(levels[part.level].size()), seen, budget))
                    return false;
                bring(levels[part.level], part, sharp == whole ? Group::Sharp : group);
            }
        }
        // What is just out of view may soon be back.
        const QRectF near = seen.adjusted(-seen.width() / 2, -seen.height() / 2, seen.width() / 2, seen.height() / 2);
        for (auto tile = m_tiles.begin(); tile != m_tiles.end();) {
            const bool isPast = tile->group == Group::Before
                || (tile->group == Group::Sharp && sharp != whole && !tile->place.intersects(near));
            tile = isPast ? drop(tile) : tile + 1;
        }
        return false;
    }

private:
    // From the bottom to the top. Before: of another size or picture, until this one is there.
    enum class Group : quint8 { Whole, Before, Sharp };

    struct Tile
    {
        // The picture it was cut from, and where.
        qint64 source;
        QRect pixels;
        QRectF share;
        QRectF place;
        qint64 bytes;
        Group group;
        std::unique_ptr<QSGImageNode> node;
    };

    static qreal distance(const QRectF &place, const QRectF &seen)
    {
        return QLineF(place.center(), seen.center()).length();
    }

    // The largest that is no longer than kWhole, or the smallest there is.
    static qsizetype wholeLevel(const QList<QImage> &levels)
    {
        const auto fits = [](const QImage &image) { return std::max(image.width(), image.height()) <= kWhole; };
        const auto found = std::ranges::find_if(levels, fits);
        return found == levels.end() ? levels.size() - 1 : std::distance(levels.begin(), found);
    }

    // The smallest with a pixel for each one of the screen, so that at most two by two come together in one.
    static qsizetype levelFor(const QList<QImage> &levels, QSizeF shown)
    {
        qsizetype level = 0;
        // A little less will do, as the smaller sizes are rounded.
        while (level + 1 < levels.size() && levels[level + 1].width() >= shown.width() * 0.99
               && levels[level + 1].height() >= shown.height() * 0.99)
            ++level;
        return level;
    }

    static std::vector<Part> partsOf(const QList<QImage> &levels, qsizetype level, const QRectF &rect,
                                     const QRectF &seen)
    {
        const QSize size = levels[level].size();
        std::vector<Part> parts;
        for (int y = 0; y < size.height(); y += kTile) {
            for (int x = 0; x < size.width(); x += kTile) {
                const QRect pixels = QRect(x, y, kTile, kTile).intersected(QRect(QPoint(), size));
                const QRectF place = placeOf(shareOf(pixels, size), rect);
                if (place.intersects(seen))
                    parts.push_back({level, pixels, place});
            }
        }
        return parts;
    }

    static qint64 bytesOf(const std::vector<Part> &parts, const QList<QImage> &levels)
    {
        qint64 bytes = 0;
        for (const Part &part : parts)
            bytes += part.bytes(levels[part.level].size());
        return bytes;
    }

    bool isThere(const QImage &image, const Part &part) const
    {
        return std::ranges::any_of(m_tiles, [&](const Tile &tile) {
            return tile.source == image.cacheKey() && tile.pixels == part.pixels;
        });
    }

    void put(Tile &tile, Group group)
    {
        QSGTransformNode &parent = m_groups[size_t(group)];
        tile.group = group;
        if (tile.node->parent() == &parent)
            return;
        if (tile.node->parent())
            tile.node->parent()->removeChildNode(tile.node.get());
        parent.appendChildNode(tile.node.get());
    }

    std::vector<Tile>::iterator drop(std::vector<Tile>::iterator tile)
    {
        m_held -= tile->bytes;
        m_uploads->drop(tile->bytes);
        return m_tiles.erase(tile);
    }

    // Lets go of what is out of view and then of what was there before, the farthest first.
    bool makeRoom(qint64 bytes, const QRectF &seen, qint64 budget)
    {
        while (m_held + bytes > budget) {
            const auto rank = [&](const Tile &tile) {
                const bool isIn = tile.place.intersects(seen);
                const bool canGo = tile.group == Group::Before || (tile.group == Group::Sharp && !isIn);
                return std::tuple(canGo, !isIn, distance(tile.place, seen));
            };
            const auto last = std::ranges::max_element(m_tiles, {}, rank);
            if (last == m_tiles.end() || !std::get<0>(rank(*last)))
                return false;
            drop(last);
        }
        return true;
    }

    void bring(const QImage &image, const Part &part, Group group)
    {
        const QRect cut = part.withBorder(image.size());
        Tile &tile = m_tiles.emplace_back(Tile{image.cacheKey(), part.pixels, shareOf(part.pixels, image.size()),
                                               part.place, part.bytes(image.size()), group,
                                               std::unique_ptr<QSGImageNode>(m_window->createImageNode())});
        tile.node->setFlag(QSGNode::OwnedByParent, false);
        tile.node->setOwnsTexture(true);
        tile.node->setTexture(m_window->createTextureFromImage(image.copy(cut), QQuickWindow::TextureIsOpaque));
        tile.node->setFiltering(QSGTexture::Linear);
        tile.node->setSourceRect(part.pixels.translated(-cut.topLeft()));
        tile.node->setRect(part.place);
        put(tile, group);
        m_held += tile.bytes;
        m_uploads->add(tile.bytes);
    }

    QQuickWindow *m_window;
    std::shared_ptr<TileUploads> m_uploads;
    // Outlive the tiles in them.
    std::array<QSGTransformNode, 3> m_groups;
    std::vector<Tile> m_tiles;
    qint64 m_held = 0;
};

} // namespace

PictureLayer::PictureLayer(QQuickItem *parent)
    : QQuickItem(parent)
{
    setFlag(ItemHasContents);
    // That of the parent does not come as a change.
    if (window())
        m_uploads = TileUploads::of(window());
}

FullPicture *PictureLayer::picture() const
{
    return m_picture;
}

void PictureLayer::setPicture(FullPicture *picture)
{
    if (m_picture == picture)
        return;
    if (m_picture)
        m_picture->disconnect(this);
    m_picture = picture;
    if (m_picture)
        connect(m_picture, &FullPicture::changed, this, &QQuickItem::update);
    update();
    emit pictureChanged();
}

QRectF PictureLayer::seen() const
{
    return m_seen;
}

void PictureLayer::setSeen(const QRectF &seen)
{
    if (m_seen == seen)
        return;
    m_seen = seen;
    update();
    emit seenChanged();
}

qint64 PictureLayer::budget() const
{
    return m_budget;
}

void PictureLayer::setBudget(qint64 budget)
{
    if (std::exchange(m_budget, budget) == budget)
        return;
    update();
    emit budgetChanged();
}

void PictureLayer::itemChange(ItemChange change, const ItemChangeData &value)
{
    if (change == ItemSceneChange)
        m_uploads = value.window ? TileUploads::of(value.window) : nullptr;
    QQuickItem::itemChange(change, value);
}

QSGNode *PictureLayer::updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *)
{
    auto *node = static_cast<TilesNode *>(oldNode);
    const QList<QImage> levels = m_picture ? m_picture->levels() : QList<QImage>();
    if (levels.isEmpty() || size().isEmpty()) {
        delete node;
        return nullptr;
    }
    if (!node)
        node = new TilesNode(window(), m_uploads);
    if (node->show(levels, boundingRect(), m_seen, window()->effectiveDevicePixelRatio(), m_budget))
        update();
    return node;
}
