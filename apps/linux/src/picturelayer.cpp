#include "picturelayer.h"

#include <QLineF>
#include <QQuickWindow>
#include <QSGImageNode>

#include <algorithm>
#include <memory>
#include <utility>
#include <vector>

namespace {

constexpr int kTile = 1024;
constexpr size_t kPerFrame = 2;

// Not a plain node: below one of those the software renderer loses the place of what is added later.
class TilesNode final : public QSGTransformNode
{
public:
    explicit TilesNode(QQuickWindow *window)
        : m_window(window)
    {
    }

    // Whether more of it is to be brought with the next frame.
    bool show(const QImage &image, const QRectF &rect, const QRectF &seen)
    {
        if (std::exchange(m_shown, image.cacheKey()) != image.cacheKey())
            cut(image.size());
        const QSizeF scale(rect.width() / image.width(), rect.height() / image.height());
        std::vector<std::pair<qreal, Tile *>> missing;
        for (Tile &tile : m_tiles) {
            const QRectF place(rect.topLeft() + QPointF(tile.part.x() * scale.width(), tile.part.y() * scale.height()),
                               QSizeF(tile.part.width() * scale.width(), tile.part.height() * scale.height()));
            if (tile.node)
                tile.node->setRect(place);
            else if (place.intersects(seen))
                missing.emplace_back(QLineF(place.center(), seen.center()).length(), &tile);
            tile.place = place;
        }
        const size_t count = std::min(missing.size(), kPerFrame);
        std::partial_sort(missing.begin(), missing.begin() + qsizetype(count), missing.end(),
                          [](const auto &one, const auto &other) { return one.first < other.first; });
        for (size_t index = 0; index < count; ++index)
            bring(image, *missing[index].second);
        return missing.size() > count;
    }

private:
    struct Tile
    {
        // Of the picture.
        QRect part;
        QRectF place;
        std::unique_ptr<QSGImageNode> node;
    };

    void cut(QSize size)
    {
        m_tiles.clear();
        for (int y = 0; y < size.height(); y += kTile) {
            for (int x = 0; x < size.width(); x += kTile)
                m_tiles.push_back({QRect(x, y, kTile, kTile).intersected(QRect(QPoint(), size)), {}, nullptr});
        }
    }

    void bring(const QImage &image, Tile &tile)
    {
        // With a pixel of the ones beside it, or they would not run into each other.
        const QRect part = tile.part.adjusted(-1, -1, 1, 1).intersected(image.rect());
        tile.node.reset(m_window->createImageNode());
        tile.node->setFlag(QSGNode::OwnedByParent, false);
        tile.node->setOwnsTexture(true);
        tile.node->setTexture(m_window->createTextureFromImage(
            image.copy(part), {QQuickWindow::TextureIsOpaque, QQuickWindow::TextureHasMipmaps}));
        tile.node->setFiltering(QSGTexture::Linear);
        tile.node->setMipmapFiltering(QSGTexture::Linear);
        tile.node->setSourceRect(tile.part.translated(-part.topLeft()));
        tile.node->setRect(tile.place);
        appendChildNode(tile.node.get());
    }

    QQuickWindow *m_window;
    std::vector<Tile> m_tiles;
    qint64 m_shown = 0;
};

} // namespace

PictureLayer::PictureLayer(QQuickItem *parent)
    : QQuickItem(parent)
{
    setFlag(ItemHasContents);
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

QSGNode *PictureLayer::updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *)
{
    auto *node = static_cast<TilesNode *>(oldNode);
    const QImage image = m_picture ? m_picture->image() : QImage();
    if (image.isNull() || size().isEmpty()) {
        delete node;
        return nullptr;
    }
    if (!node)
        node = new TilesNode(window());
    if (node->show(image, boundingRect(), m_seen))
        update();
    return node;
}
