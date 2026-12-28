#include "closeup.h"

#include "darkroom.h"

#include <QColorSpace>
#include <QQuickWindow>
#include <QSGImageNode>
#include <QThreadPool>

#include <algorithm>
#include <cmath>
#include <utility>

namespace {

// How much of what it shows a key moves it by.
constexpr qreal kStep = 0.25;

rust::Slice<const std::uint8_t> bytes(const QImage &image)
{
    return {image.constBits(), size_t(image.sizeInBytes())};
}

QPointF within(QPointF point, const QRectF &rect)
{
    return {std::clamp(point.x(), rect.left(), rect.right()), std::clamp(point.y(), rect.top(), rect.bottom())};
}

// Whether each pixel stays one, however the photo is turned and mirrored.
bool isUpright(const QMatrix4x4 &placing)
{
    const bool lies = qFuzzyIsNull(placing(0, 1)) && qFuzzyIsNull(placing(1, 0));
    const bool stands = qFuzzyIsNull(placing(0, 0)) && qFuzzyIsNull(placing(1, 1));
    return (lies || stands) && placing(3, 0) == 0 && placing(3, 1) == 0;
}

} // namespace

CloseUp::CloseUp(QQuickItem *parent)
    : QQuickItem(parent)
{
    setFlag(ItemHasContents);
}

CloseUp::~CloseUp()
{
    if (m_editor)
        m_editor->darkroom()->setMagnified(false);
}

PhotoEditor *CloseUp::editor() const
{
    return m_editor;
}

void CloseUp::setEditor(PhotoEditor *editor)
{
    if (m_editor == editor)
        return;
    if (m_editor) {
        m_editor->disconnect(this);
        m_editor->darkroom()->setMagnified(false);
    }
    m_editor = editor;
    if (m_editor) {
        connect(m_editor, &PhotoEditor::opened, this, &CloseUp::forget);
        connect(m_editor, &PhotoEditor::changed, this, &CloseUp::follow);
        connect(m_editor, &PhotoEditor::developed, this, &CloseUp::follow);
    }
    forget();
    emit editorChanged();
}

FullPicture *CloseUp::picture() const
{
    return m_picture;
}

void CloseUp::setPicture(FullPicture *picture)
{
    if (m_picture == picture)
        return;
    if (m_picture)
        m_picture->disconnect(this);
    m_picture = picture;
    if (m_picture) {
        connect(m_picture, &FullPicture::changed, this, [this] {
            // It holds a photo in memory that nobody wants any more.
            if (m_picture->image().isNull())
                m_order.reset();
            emit pictureChanged();
            follow();
        });
    }
    emit pictureChanged();
    follow();
}

int CloseUp::side() const
{
    return m_side;
}

void CloseUp::setSide(int side)
{
    if (std::exchange(m_side, side) == side)
        return;
    emit sideChanged();
    follow();
}

QRectF CloseUp::shown() const
{
    return m_shown;
}

bool CloseUp::isPlain() const
{
    return m_plain;
}

void CloseUp::setPlain(bool plain)
{
    if (std::exchange(m_plain, plain) == plain)
        return;
    emit plainChanged();
    draw();
}

bool CloseUp::isReady() const
{
    return !m_image.isNull();
}

bool CloseUp::isForeign() const
{
    return m_editor && m_picture && m_picture->status() == FullPicture::Status::Ready
        && QSizeF(m_picture->image().size()) != m_editor->photo();
}

QImage CloseUp::image() const
{
    return m_image;
}

QRect CloseUp::part() const
{
    return m_order ? m_order->part : QRect();
}

void CloseUp::put(QPointF point)
{
    if (!m_editor || m_editor->photo().isEmpty())
        return;
    const QPointF at = m_editor->placing().inverted().map(within(point, m_editor->crop()));
    m_chosen = {at.x() / m_editor->photo().width(), at.y() / m_editor->photo().height()};
    follow();
}

void CloseUp::move(int right, int down)
{
    if (!m_shown.isEmpty())
        put(m_shown.center() + QPointF(right, down) * kStep * m_side);
}

void CloseUp::forget()
{
    ++m_generation;
    m_chosen.reset();
    m_found.reset();
    m_order.reset();
    m_excerpt.reset();
    m_looking = false;
    if (!std::exchange(m_image, {}).isNull())
        emit drawn();
    follow();
    update();
}

void CloseUp::follow()
{
    if (m_editor) {
        m_editor->darkroom()->setMagnified(isVisible() && m_picture
                                           && m_picture->status() == FullPicture::Status::Ready && !isForeign());
    }
    look();
    lay();
    draw();
}

void CloseUp::look()
{
    const auto room = m_editor ? m_editor->darkroom()->room() : nullptr;
    if (!isVisible() || !room || !m_editor->library() || m_looking)
        return;
    const QRectF crop = m_editor->crop();
    if (m_found && m_lookedAt == crop)
        return;
    m_looking = true;
    PhotoLibrary *library = m_editor->library();
    const auto finish = std::make_shared<const rust::Box<elea::bridge::Finish>>(m_editor->settings().finish());
    library->workers().start([library, self = QPointer<CloseUp>(this), room, finish, crop, generation = m_generation] {
        const elea::bridge::Spot spot = (*finish)->busiest(**room);
        // The library outlives its workers; this item may not.
        QMetaObject::invokeMethod(
            library, [self, spot, crop, generation] {
                if (!self || self->m_generation != generation)
                    return;
                self->m_looking = false;
                self->m_found = {spot.x, spot.y};
                self->m_lookedAt = crop;
                self->follow();
            },
            Qt::QueuedConnection);
    });
}

void CloseUp::lay()
{
    QRectF shown;
    if (m_editor && m_side > 0 && m_found) {
        const QRectF crop = m_editor->crop();
        const QSizeF photo = m_editor->photo();
        const auto inFrame = [&](QPointF place) {
            return m_editor->placing().map(QPointF(place.x() * photo.width(), place.y() * photo.height()));
        };
        const QPointF found = inFrame(*m_found);
        const QPointF chosen = m_chosen ? inFrame(*m_chosen) : found;
        const QSizeF size(std::min(qreal(m_side), std::floor(crop.width())),
                          std::min(qreal(m_side), std::floor(crop.height())));
        const QPointF half(size.width() / 2, size.height() / 2);
        // As far from the edges of the crop as leaves it filled.
        const QRectF middles(crop.topLeft() + half, crop.bottomRight() - half);
        const QPointF corner = within(crop.contains(chosen) ? chosen : found, middles) - half;
        shown = {QPointF(std::round(corner.x()), std::round(corner.y())), size};
    }
    if (m_shown == shown)
        return;
    m_shown = shown;
    emit shownChanged();
}

QRect CloseUp::partOf(QRectF shown) const
{
    const QMatrix4x4 placing = m_editor->placing();
    const QMatrix4x4 back = placing.inverted();
    const QRectF reached = QPolygonF({back.map(shown.topLeft()), back.map(shown.topRight()),
                                      back.map(shown.bottomRight()), back.map(shown.bottomLeft())})
                               .boundingRect();
    // Numbers of 32 bits are off by a little, which is no further pixel. What is askew mixes pixels with the next ones.
    constexpr qreal kLittle = 0.01;
    const QRect part = isUpright(placing) ? reached.adjusted(kLittle, kLittle, -kLittle, -kLittle).toAlignedRect()
                                          : reached.toAlignedRect().adjusted(-1, -1, 1, 1);
    return part.intersected(QRect(QPoint(), m_picture->image().size()));
}

bool CloseUp::isDone(const Order &order) const
{
    return m_order && m_order->full.cacheKey() == order.full.cacheKey() && m_order->part == order.part
        && m_order->plain == order.plain && m_order->photo == order.photo
        && (*m_order->light)->develops_as(**order.light);
}

void CloseUp::draw()
{
    // What is made now is followed by another one.
    if (m_busy || !isVisible() || !m_editor || !m_editor->library() || !m_picture || m_shown.isEmpty()
        || m_picture->status() != FullPicture::Status::Ready || isForeign())
        return;
    const auto room = m_editor->darkroom()->room();
    const Order order{m_picture->image(), partOf(m_shown),
                      std::make_shared<const rust::Box<elea::bridge::Light>>(m_editor->settings().light()),
                      m_editor->darkroom()->photo(), m_plain};
    // The other one comes in a moment.
    const bool isWide = order.full.colorSpace() == QColorSpace(QColorSpace::DisplayP3);
    if (!room || !order.photo || order.photo->isWide != isWide || order.part.isEmpty() || isDone(order))
        return;
    const bool isCut = m_order && m_order->full.cacheKey() == order.full.cacheKey() && m_order->part == order.part
        && (*m_order->light)->colours_as(**order.light);
    m_busy = true;
    PhotoLibrary *library = m_editor->library();
    library->workers().start([library, self = QPointer<CloseUp>(this), room, order, known = isCut ? m_excerpt : nullptr,
                              isWide, generation = m_generation] {
        const QRect &part = order.part;
        const Excerpt excerpt = known
            ? known
            : std::make_shared<const rust::Box<elea::bridge::Excerpt>>(elea::bridge::new_excerpt(
                  bytes(order.full), quint32(order.full.width()), quint32(order.full.height()), isWide,
                  **order.light,
                  {quint32(part.x()), quint32(part.y()), quint32(part.x() + part.width()),
                   quint32(part.y() + part.height())}));
        const QImage image = toQImage(
            order.plain ? (*excerpt)->plain() : (*room)->close_up(**excerpt, **order.light, **order.photo->development));
        // The library outlives its workers; this item may not.
        QMetaObject::invokeMethod(
            library, [self, order, excerpt, image, generation] {
                if (!self)
                    return;
                self->m_busy = false;
                if (self->m_generation == generation)
                    self->take(order, excerpt, image);
                self->draw();
            },
            Qt::QueuedConnection);
    });
}

void CloseUp::take(const Order &order, const Excerpt &excerpt, const QImage &image)
{
    m_order = order;
    m_excerpt = excerpt;
    m_image = image;
    update();
    emit drawn();
}

void CloseUp::itemChange(ItemChange change, const ItemChangeData &value)
{
    QQuickItem::itemChange(change, value);
    if (change == ItemVisibleHasChanged)
        follow();
}

QSGNode *CloseUp::updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *)
{
    auto *node = static_cast<QSGImageNode *>(oldNode);
    if (m_image.isNull() || !m_order || !m_editor) {
        delete node;
        return nullptr;
    }
    const bool isNew = !node;
    if (isNew) {
        node = window()->createImageNode();
        node->setOwnsTexture(true);
    }
    if (std::exchange(m_brought, m_image.cacheKey()) != m_image.cacheKey() || isNew)
        node->setTexture(window()->createTextureFromImage(m_image, QQuickWindow::TextureIsOpaque));
    node->setFiltering(isUpright(m_editor->placing()) ? QSGTexture::Nearest : QSGTexture::Linear);
    node->setRect(QRectF(m_order->part));
    return node;
}
