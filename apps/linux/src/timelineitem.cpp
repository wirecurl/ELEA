#include "timelineitem.h"

#include "assets.h"

#include <QAccessible>
#include <QNativeGestureEvent>
#include <QPainter>
#include <QPainterPath>
#include <QQuickWindow>
#include <QSGGeometryNode>
#include <QSGImageNode>
#include <QSGRectangleNode>
#include <QSGTexture>
#include <QSGTextureMaterial>
#include <QSGVertexColorMaterial>

#include <algorithm>
#include <limits>
#include <cmath>
#include <deque>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

using namespace Qt::StringLiterals;

namespace {

constexpr qreal kMorphSeconds = 0.42;
constexpr qreal kPinchStep = 0.16;        // accumulated pinch scale per zoom level
// Longest tile side in device pixels up to which each thumbnail size stays sharp.
constexpr qreal kSmallThumbnailMaxTile = 96;
constexpr qreal kRegularThumbnailMaxTile = 360;
// Creating textures gets slower as the atlas fills, so they are limited by time rather than count;
// whatever does not fit waits for the next frame.
constexpr qint64 kTextureBudgetNs = 1'500'000;
constexpr size_t kMaxPendingUploads = 1500; // older decoded images are dropped, likely scrolled past
constexpr size_t kMinCachedTextures = 700;
constexpr size_t kMinCachedPlaceholders = 1500;
constexpr size_t kMinCachedLarge = 120;

ThumbnailSize sizeFor(const QRectF &tile, qreal devicePixelRatio)
{
    const qreal pixels = std::max(tile.width(), tile.height()) * devicePixelRatio;
    if (pixels <= kSmallThumbnailMaxTile)
        return ThumbnailSize::Small;
    return pixels <= kRegularThumbnailMaxTile ? ThumbnailSize::Regular : ThumbnailSize::Large;
}
constexpr qint64 kMovingLingerNs = 250'000'000;
constexpr int kAmbientSamples = 48;
constexpr qreal kSelectionWidth = 3;
// The check mark on photos while picking: its size and how far it sits from the corner. Tiles without marks only take
// on the colour.
constexpr qreal kCheckSize = 22;
constexpr qreal kCheckMargin = 6;
constexpr qreal kCheckGap = 4; // to the mark beside it
constexpr qreal kPickedWash = 0.28;
// Sweeping this close to the top or bottom scrolls, faster the closer it gets.
constexpr qreal kSweepEdge = 56;
constexpr qreal kSweepScrollRate = 24; // px/s for each px into the edge
constexpr qsizetype kMaxDayMarks = 24;
// Narrower photos have no room for the name of their day, and one mostly under the header shows none.
constexpr qreal kDayMinTile = 140;
constexpr qreal kDayLabelTop = 40;
// Darkens the top of the photo so the label stays readable on bright or busy ones.
constexpr qreal kDayShade = 88;
constexpr int kDayShadeAlpha = 140;

qreal easeOut(qreal t)
{
    return 1 - std::pow(1 - t, 4);
}

QRectF lerp(const QRectF &a, const QRectF &b, qreal t)
{
    return {a.x() + (b.x() - a.x()) * t, a.y() + (b.y() - a.y()) * t,
            a.width() + (b.width() - a.width()) * t, a.height() + (b.height() - a.height()) * t};
}

// The centre of the texture with the tile's aspect ratio.
QRectF cropFor(const QSize &texture, const QRectF &tile)
{
    const qreal tileAspect = tile.width() / std::max<qreal>(1e-3, tile.height());
    const qreal w = texture.width();
    const qreal h = texture.height();
    if (w / h > tileAspect) {
        const qreal cropped = h * tileAspect;
        return {(w - cropped) / 2, 0, cropped, h};
    }
    const qreal cropped = w / tileAspect;
    return {0, (h - cropped) / 2, w, cropped};
}

QImage checkImage(qreal devicePixelRatio, const QColor &color, bool checked)
{
    const int size = int(std::ceil(kCheckSize * devicePixelRatio));
    QImage image(size, size, QImage::Format_ARGB32_Premultiplied);
    image.fill(Qt::transparent);
    QPainter painter(&image);
    painter.setRenderHint(QPainter::Antialiasing);
    painter.scale(devicePixelRatio, devicePixelRatio);
    painter.setPen(QPen(Qt::white, 1.5));
    painter.setBrush(checked ? color : QColor(0, 0, 0, 70));
    painter.drawEllipse(QRectF(1, 1, kCheckSize - 2, kCheckSize - 2));
    if (checked) {
        QPainterPath tick(QPointF(6.5, 11.5));
        tick.lineTo(9.5, 14.5);
        tick.lineTo(15.5, 8);
        painter.setPen(QPen(Qt::white, 2, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin));
        painter.setBrush(Qt::NoBrush);
        painter.drawPath(tick);
    }
    return image;
}

// Lives on the render thread and owns everything that must be destroyed there.
class TimelineNode final : public QSGNode
{
public:
    struct Thumb
    {
        QSGTexture *texture; // null when there is no picture
        quint64 lastUsed;
        ThumbnailLoader::Shows shows;
    };

    TimelineNode()
    {
        appendChildNode(&tileRoot);
        appendChildNode(&marks);
        appendChildNode(&overlay);
        tileRoot.setFlag(OwnedByParent, false);
        marks.setFlag(OwnedByParent, false);
        overlay.setFlag(OwnedByParent, false);
        for (QSGGeometryNode *colors : {&swatchNode, &washNode, &shadeNode}) {
            colors->setFlag(OwnedByParent, false);
            colors->setGeometry(new QSGGeometry(QSGGeometry::defaultAttributes_ColoredPoint2D(), 0));
            colors->geometry()->setDrawingMode(QSGGeometry::DrawTriangles);
            colors->setMaterial(new QSGVertexColorMaterial);
            colors->setFlags(QSGNode::OwnsGeometry | QSGNode::OwnsMaterial);
        }
        tileRoot.appendChildNode(&swatchNode);
        marks.appendChildNode(&washNode);
        marks.appendChildNode(&shadeNode);
        signNode.setFlag(OwnedByParent, false);
        signNode.setGeometry(new QSGGeometry(QSGGeometry::defaultAttributes_TexturedPoint2D(), 0));
        signNode.geometry()->setDrawingMode(QSGGeometry::DrawTriangles);
        signNode.setFlag(QSGNode::OwnsGeometry);
    }

    ~TimelineNode() override
    {
        for (auto &[id, thumb] : thumbs)
            delete thumb.texture;
        for (auto &[id, thumb] : large)
            delete thumb.texture;
        for (auto &[id, thumb] : placeholders)
            delete thumb.texture;
        removeAllChildNodes();
        tileRoot.removeAllChildNodes();
        for (QSGImageNode *node : tiles)
            delete node;
        overlay.removeAllChildNodes();
        for (QSGRectangleNode *node : frame)
            delete node;
        marks.removeAllChildNodes();
        for (QSGImageNode *node : checks)
            delete node;
        for (QSGTexture *texture : checkTextures)
            delete texture;
        delete signTexture;
    }

    QSGImageNode *tile(QQuickWindow *window, size_t i, QSGTexture *texture)
    {
        if (i < tiles.size())
            return tiles[i];
        QSGImageNode *node = window->createImageNode();
        node->setOwnsTexture(false);
        node->setFiltering(QSGTexture::Linear);
        // The software renderer reads the texture as soon as the node joins the tree.
        node->setTexture(texture);
        tileRoot.appendChildNode(node);
        tiles.push_back(node);
        return node;
    }

    void trim(size_t used)
    {
        while (tiles.size() > used) {
            QSGImageNode *node = tiles.back();
            tiles.pop_back();
            tileRoot.removeChildNode(node);
            delete node;
        }
    }

    // Flat colours for tiles whose placeholder has not been uploaded yet, all in one draw call.
    void setSwatches(const std::vector<std::pair<QRectF, QRgb>> &swatches)
    {
        fill(swatchNode, swatches);
    }

    // A translucent colour over picked photos.
    void setWashes(const std::vector<QRectF> &rects, const QColor &color)
    {
        // The material expects premultiplied colours.
        const QRgb rgb = qPremultiply(qRgba(color.red(), color.green(), color.blue(), int(255 * kPickedWash)));
        std::vector<std::pair<QRectF, QRgb>> washes;
        washes.reserve(rects.size());
        for (const QRectF &rect : rects)
            washes.emplace_back(rect, rgb);
        fill(washNode, washes);
    }

    // Darkens the top of photos, less and less further down.
    void setShades(const std::vector<QRectF> &rects)
    {
        QSGGeometry *geometry = shadeNode.geometry();
        geometry->allocate(int(rects.size() * 6));
        auto *v = geometry->vertexDataAsColoredPoint2D();
        for (const QRectF &r : rects) {
            for (const QPointF &p : corners(r))
                (v++)->set(float(p.x()), float(p.y()), 0, 0, 0, p.y() > r.top() ? 0 : kDayShadeAlpha);
        }
        shadeNode.markDirty(QSGNode::DirtyGeometry);
    }

    // The marks on the tiles, all from one texture in one draw call.
    void setMarks(QQuickWindow *window, const std::vector<MarkQuad> &quads)
    {
        const qreal dpr = window->effectiveDevicePixelRatio();
        if (!quads.empty() && (signTexture == nullptr || signDpr != dpr)) {
            delete signTexture;
            signTexture = window->createTextureFromImage(markSheet(dpr));
            signDpr = dpr;
            signMaterial.setTexture(signTexture);
            signMaterial.setFiltering(QSGTexture::Linear);
            signNode.setMaterial(&signMaterial);
            signNode.markDirty(QSGNode::DirtyMaterial);
            // Without a texture there is nothing the renderer could draw it with.
            if (signNode.parent() == nullptr)
                marks.insertChildNodeAfter(&signNode, &shadeNode);
        }
        QSGGeometry *geometry = signNode.geometry();
        geometry->allocate(int(quads.size() * 6));
        auto *v = geometry->vertexDataAsTexturedPoint2D();
        for (const auto &[target, source] : quads) {
            // On whole pixels, where the thin lines stay sharp.
            const QPointF position(std::round(target.x() * dpr) / dpr, std::round(target.y() * dpr) / dpr);
            const auto from = corners(source);
            const auto to = corners({position, target.size()});
            for (size_t i = 0; i < to.size(); ++i)
                (v++)->set(float(to[i].x()), float(to[i].y()), float(from[i].x()), float(from[i].y()));
        }
        signNode.markDirty(QSGNode::DirtyGeometry);
    }

    // Circles on photos while picking, checked on the picked ones.
    void setChecks(QQuickWindow *window, const std::vector<std::pair<QRectF, bool>> &rects, const QColor &color)
    {
        const qreal dpr = window->effectiveDevicePixelRatio();
        if (!rects.empty() && (checkTextures[0] == nullptr || checkDpr != dpr || checkColor != color)) {
            for (size_t i = 0; i < checkTextures.size(); ++i) {
                delete checkTextures[i];
                checkTextures[i] = window->createTextureFromImage(checkImage(dpr, color, i == 1));
            }
            checkDpr = dpr;
            checkColor = color;
        }
        for (size_t i = 0; i < rects.size(); ++i) {
            QSGTexture *texture = checkTextures[rects[i].second ? 1 : 0];
            if (i == checks.size()) {
                QSGImageNode *node = window->createImageNode();
                node->setOwnsTexture(false);
                node->setFiltering(QSGTexture::Linear);
                node->setTexture(texture);
                marks.appendChildNode(node);
                checks.push_back(node);
            }
            checks[i]->setTexture(texture);
            checks[i]->setRect(rects[i].first);
        }
        while (checks.size() > rects.size()) {
            marks.removeChildNode(checks.back());
            delete checks.back();
            checks.pop_back();
        }
    }

    // Two triangles.
    static std::array<QPointF, 6> corners(const QRectF &r)
    {
        return {r.topLeft(), r.topRight(), r.bottomLeft(), r.topRight(), r.bottomRight(), r.bottomLeft()};
    }

    static void fill(QSGGeometryNode &node, const std::vector<std::pair<QRectF, QRgb>> &rects)
    {
        QSGGeometry *geometry = node.geometry();
        geometry->allocate(int(rects.size() * 6));
        auto *v = geometry->vertexDataAsColoredPoint2D();
        for (const auto &[r, rgb] : rects) {
            const auto red = uchar(qRed(rgb)), green = uchar(qGreen(rgb)), blue = uchar(qBlue(rgb));
            const auto alpha = uchar(qAlpha(rgb));
            for (const QPointF &p : corners(r))
                (v++)->set(float(p.x()), float(p.y()), red, green, blue, alpha);
        }
        node.markDirty(QSGNode::DirtyGeometry);
    }

    void showFrame(QQuickWindow *window, const QRectF &rect, const QColor &color)
    {
        if (frame.empty()) {
            for (int i = 0; i < 4; ++i) {
                frame.push_back(window->createRectangleNode());
                overlay.appendChildNode(frame.back());
            }
        }
        const qreal w = kSelectionWidth;
        const std::array<QRectF, 4> edges{QRectF(rect.left(), rect.top(), rect.width(), w),
                                          QRectF(rect.left(), rect.bottom() - w, rect.width(), w),
                                          QRectF(rect.left(), rect.top() + w, w, rect.height() - 2 * w),
                                          QRectF(rect.right() - w, rect.top() + w, w, rect.height() - 2 * w)};
        for (size_t i = 0; i < 4; ++i) {
            frame[i]->setRect(edges[i]);
            frame[i]->setColor(color);
        }
    }

    void hideFrame()
    {
        overlay.removeAllChildNodes();
        for (QSGRectangleNode *node : frame)
            delete node;
        frame.clear();
    }

    // What is missing is asked for again, and what stands in for it stays until then.
    void forgetMissing()
    {
        for (auto *cache : {&thumbs, &large}) {
            std::erase_if(*cache, [](const auto &entry) { return entry.second.texture == nullptr; });
            for (auto &[key, thumb] : *cache) {
                if (thumb.shows.state == ThumbnailLoader::State::Missing)
                    thumb.shows.state = ThumbnailLoader::State::Awaited;
            }
        }
    }

    template <typename Key>
    void evict(std::unordered_map<Key, Thumb> &cache, size_t capacity) const
    {
        if (cache.size() <= capacity + capacity / 10)
            return;
        std::vector<std::pair<quint64, Key>> candidates;
        for (const auto &[id, thumb] : cache) {
            if (thumb.lastUsed < frame_)
                candidates.emplace_back(thumb.lastUsed, id);
        }
        const size_t excess = std::min(candidates.size(), cache.size() - capacity);
        std::partial_sort(candidates.begin(), candidates.begin() + qsizetype(excess), candidates.end());
        for (size_t i = 0; i < excess; ++i) {
            auto it = cache.find(candidates[i].second);
            delete it->second.texture;
            cache.erase(it);
        }
    }

    QSGNode tileRoot;
    QSGNode marks;
    QSGNode overlay;
    std::unordered_map<ThumbnailKey, Thumb> thumbs; // keyed by thumbnailKey(), small and regular sizes
    std::unordered_map<ThumbnailKey, Thumb> large;  // keyed by thumbnailKey(), large size only

    std::unordered_map<ThumbnailKey, Thumb> &cacheFor(ThumbnailKey key)
    {
        return thumbnailSize(key) == ThumbnailSize::Large ? large : thumbs;
    }
    std::unordered_map<qint64, Thumb> placeholders; // keyed by asset
    using Upload = std::pair<ThumbnailKey, ThumbnailLoader::Decoded>;
    std::deque<Upload> uploads; // decoded, waiting for upload budget
    std::unordered_set<ThumbnailKey> uploadKeys;
    QSGGeometryNode swatchNode;
    std::vector<QSGImageNode *> tiles;
    std::vector<QSGRectangleNode *> frame;
    QSGGeometryNode washNode;
    QSGGeometryNode shadeNode;
    QSGGeometryNode signNode;
    QSGTextureMaterial signMaterial;
    QSGTexture *signTexture = nullptr;
    qreal signDpr = 0;
    std::vector<QSGImageNode *> checks;
    std::array<QSGTexture *, 2> checkTextures{}; // unchecked, checked
    qreal checkDpr = 0;
    QColor checkColor;
    quint64 frame_ = 0;
};

} // namespace

int TimelineGrid::rowAt(qreal y) const
{
    if (rows.empty())
        return -1;
    const auto it = std::upper_bound(rows.begin(), rows.end(), y, [](qreal value, const Row &row) {
        return value < row.y;
    });
    return int(std::max<std::ptrdiff_t>(0, std::distance(rows.begin(), it) - 1));
}

QRectF TimelineGrid::rect(int index) const
{
    const auto i = size_t(index);
    return {x[i], y[i], width[i], height[i]};
}

TimelineItem::TimelineItem(QQuickItem *parent)
    : QQuickItem(parent)
{
    setFlag(ItemHasContents);
    setAcceptedMouseButtons(Qt::LeftButton | Qt::RightButton);
    setClip(true);
    m_clock.start();
}

Assets *TimelineItem::assets() const
{
    return m_assets;
}

void TimelineItem::setAssets(Assets *assets)
{
    if (m_assets == assets)
        return;
    if (m_assets)
        disconnect(m_assets, nullptr, this, nullptr);
    m_assets = assets;
    if (m_assets) {
        connect(m_assets, &Assets::reset, this, &TimelineItem::assetsReset);
        connect(m_assets, &Assets::libraryChanged, this, &TimelineItem::connectLoader);
    }
    connectLoader();
    m_scroll = 0;
    m_topKey = -1;
    invalidateLayout();
    emit assetsChanged();
}

void TimelineItem::connectLoader()
{
    disconnect(m_loaderConnection);
    if (ThumbnailLoader *loader = m_assets ? m_assets->loader() : nullptr)
        m_loaderConnection = connect(loader, &ThumbnailLoader::ready, this, &QQuickItem::update, Qt::QueuedConnection);
    disconnect(m_problemConnection);
    if (const PhotoLibrary *library = m_assets ? m_assets->library() : nullptr) {
        m_problemConnection = connect(library, &PhotoLibrary::problemChanged, this, [this, library] {
            if (library->problem() != PhotoLibrary::Problem::None)
                return;
            m_retryMissing = true;
            update();
        });
    }
}

void TimelineItem::assetsReset()
{
    // Indices shifted: find the photo that was at the top edge and keep it there. A view at the very
    // top stays there, so what comes before that photo is seen.
    const int index = m_assets && m_scroll > 0 ? m_assets->indexOfKey(m_topKey) : -1;
    const auto &old = m_grids[size_t(m_level)];
    const qreal offset = index >= 0 && old && size_t(m_topIndex) < old->rowOf.size()
        ? old->rect(m_topIndex).top() - m_scroll
        : 0;
    m_grids.fill(nullptr);
    m_morphProgress = 1;
    m_morphFrom = {};
    m_yearMarksValid = false;
    m_retryMissing = true;
    m_topIndex = 0;
    setSelectedIndex(-1);
    setHiddenIndex(-1);
    setScroll(index >= 0 ? gridFor(m_level)->rect(index).top() - offset : m_scroll);
    update();
    emit layoutChanged();
    emit yearMarksChanged();
}

qreal TimelineItem::leftInset() const
{
    return m_leftInset;
}

void TimelineItem::setLeftInset(qreal inset)
{
    if (qFuzzyCompare(m_leftInset, inset))
        return;
    m_leftInset = inset;
    invalidateLayout();
}

qreal TimelineItem::rightInset() const
{
    return m_rightInset;
}

void TimelineItem::setRightInset(qreal inset)
{
    if (qFuzzyCompare(m_rightInset, inset))
        return;
    m_rightInset = inset;
    invalidateLayout();
}

qreal TimelineItem::topInset() const
{
    return m_topInset;
}

void TimelineItem::setTopInset(qreal inset)
{
    if (qFuzzyCompare(m_topInset, inset))
        return;
    m_topInset = inset;
    invalidateLayout();
}

qreal TimelineItem::bottomInset() const
{
    return m_bottomInset;
}

void TimelineItem::setBottomInset(qreal inset)
{
    if (qFuzzyCompare(m_bottomInset, inset))
        return;
    m_bottomInset = inset;
    invalidateLayout();
}

qreal TimelineItem::spacing() const
{
    return m_spacing;
}

void TimelineItem::setSpacing(qreal spacing)
{
    if (qFuzzyCompare(m_spacing, spacing))
        return;
    m_spacing = spacing;
    invalidateLayout();
}

bool TimelineItem::justified() const
{
    return m_justified;
}

void TimelineItem::setJustified(bool justified)
{
    if (m_justified == justified)
        return;
    m_justified = justified;
    invalidateLayout();
}

TimelineItem::Sections TimelineItem::sections() const
{
    return m_sections;
}

void TimelineItem::setSections(Sections sections)
{
    if (m_sections == sections)
        return;
    m_sections = sections;
    invalidateLayout();
}

qreal TimelineItem::headerHeight() const
{
    return m_headerHeight;
}

void TimelineItem::setHeaderHeight(qreal height)
{
    if (qFuzzyCompare(m_headerHeight, height))
        return;
    m_headerHeight = height;
    invalidateLayout();
}

int TimelineItem::monthSectionsFrom() const
{
    return m_monthSectionsFrom;
}

void TimelineItem::setMonthSectionsFrom(int columns)
{
    if (m_monthSectionsFrom == columns)
        return;
    m_monthSectionsFrom = columns;
    invalidateLayout();
}

bool TimelineItem::markDays() const
{
    return m_markDays;
}

void TimelineItem::setMarkDays(bool mark)
{
    if (m_markDays == mark)
        return;
    m_markDays = mark;
    updateHeaders();
    emit layoutChanged();
}

int TimelineItem::sectionsUpTo() const
{
    return m_sectionsUpTo;
}

void TimelineItem::setSectionsUpTo(int columns)
{
    if (m_sectionsUpTo == columns)
        return;
    m_sectionsUpTo = columns;
    invalidateLayout();
}

int TimelineItem::mosaicUpTo() const
{
    return m_mosaicUpTo;
}

void TimelineItem::setMosaicUpTo(int columns)
{
    if (m_mosaicUpTo == columns)
        return;
    m_mosaicUpTo = columns;
    invalidateLayout();
}

bool TimelineItem::mosaicAt(int level) const
{
    return m_mosaicUpTo > 0 && kColumns[size_t(level)] <= m_mosaicUpTo;
}

TimelineItem::Sections TimelineItem::sectionsAt(int level) const
{
    if (m_sectionsUpTo > 0 && kColumns[size_t(level)] > m_sectionsUpTo)
        return Sections::None;
    if (m_sections == Sections::Day && m_monthSectionsFrom > 0 && kColumns[size_t(level)] >= m_monthSectionsFrom)
        return Sections::Month;
    return m_sections;
}

int TimelineItem::zoomLevel() const
{
    return m_level;
}

void TimelineItem::setZoomLevel(int level)
{
    level = std::clamp(level, 0, int(kColumns.size()) - 1);
    if (level == m_level)
        return;
    m_level = level;
    invalidateLayout();
    emit zoomLevelChanged();
}

int TimelineItem::zoomLevelCount() const
{
    return int(kColumns.size());
}

int TimelineItem::columns() const
{
    return kColumns[size_t(m_level)];
}

int TimelineItem::topIndex() const
{
    return m_topIndex;
}

int TimelineItem::bottomIndex() const
{
    return m_bottomIndex;
}

int TimelineItem::hiddenIndex() const
{
    return m_hiddenIndex;
}

void TimelineItem::setHiddenIndex(int index)
{
    if (m_hiddenIndex == index)
        return;
    m_hiddenIndex = index;
    update();
    emit hiddenIndexChanged();
}

int TimelineItem::selectedIndex() const
{
    return m_selectedIndex;
}

void TimelineItem::setSelectedIndex(int index)
{
    if (m_selectedIndex == index)
        return;
    m_selectedIndex = index;
    update();
    emit selectedIndexChanged();
}

int TimelineItem::heardIndex() const
{
    return QAccessible::isActive() ? m_selectedIndex : -1;
}

QColor TimelineItem::selectionColor() const
{
    return m_selectionColor;
}

void TimelineItem::setSelectionColor(const QColor &color)
{
    if (m_selectionColor == color)
        return;
    m_selectionColor = color;
    update();
    emit selectionColorChanged();
}

Selection *TimelineItem::selection() const
{
    return m_selection;
}

void TimelineItem::setSelection(Selection *selection)
{
    if (m_selection == selection)
        return;
    if (m_selection)
        disconnect(m_selection, nullptr, this, nullptr);
    m_selection = selection;
    if (m_selection) {
        connect(m_selection, &Selection::changed, this, &QQuickItem::update);
        connect(m_selection, &Selection::activeChanged, this, &QQuickItem::update);
    }
    update();
    emit selectionChanged();
}

QColor TimelineItem::checkColor() const
{
    return m_checkColor;
}

void TimelineItem::setCheckColor(const QColor &color)
{
    if (m_checkColor == color)
        return;
    m_checkColor = color;
    update();
    emit checkColorChanged();
}

bool TimelineItem::marksShared() const
{
    return m_marksShared;
}

void TimelineItem::setMarksShared(bool marks)
{
    if (m_marksShared == marks)
        return;
    m_marksShared = marks;
    updateHeaders();
    update();
    emit marksSharedChanged();
}

TileMarks TimelineItem::marksOf(int index) const
{
    return {m_assets->stackSize(index), m_marksShared && m_assets->isShared(index), m_assets->isLivePhoto(index)};
}

void TimelineItem::updateSweep()
{
    if (m_selection)
        m_selection->sweepTo(indexAt(layout(), m_pointer));
}

bool TimelineItem::scrollSweep(qreal dt)
{
    if (!m_sweeping)
        return false;
    const qreal top = m_topInset + kSweepEdge;
    const qreal bottom = height() - kSweepEdge;
    const qreal depth = m_pointer.y() < top ? m_pointer.y() - top : std::max<qreal>(0, m_pointer.y() - bottom);
    if (depth == 0)
        return false;
    const qreal before = m_scroll;
    setScroll(m_scroll + std::clamp(depth, -kSweepEdge, kSweepEdge) * kSweepScrollRate * dt);
    if (m_scroll == before)
        return false;
    updateSweep();
    return true;
}

int TimelineItem::neighbourOf(int index, int key) const
{
    const int count = m_assets ? m_assets->count() : 0;
    if (key == Qt::Key_Left || key == Qt::Key_Right)
        return std::clamp(index + (key == Qt::Key_Right ? 1 : -1), 0, count - 1);
    const auto grid = gridFor(m_level);
    if (size_t(index) >= grid->rowOf.size())
        return index;
    const QRectF here = grid->rect(index);
    // Mosaic tiles span rows, so the next row is the first that starts below this tile, and the
    // one before the first that ends above it.
    const bool down = key == Qt::Key_Down;
    int row = grid->rowOf[size_t(index)];
    const auto &rows = grid->rows;
    if (down) {
        do
            ++row;
        while (size_t(row) < rows.size() && rows[size_t(row)].y < here.bottom() - 0.5);
    } else {
        do
            --row;
        while (row >= 0 && rows[size_t(row)].y + rows[size_t(row)].height > here.top() + 0.5);
    }
    if (row < 0 || size_t(row) >= rows.size())
        return index;
    int nearest = index;
    qreal distance = std::numeric_limits<qreal>::max();
    for (int i = rows[size_t(row)].first; i <= rows[size_t(row)].last; ++i) {
        if (grid->rowOf[size_t(i)] != row)
            continue;
        const qreal d = std::abs(grid->rect(i).center().x() - here.center().x());
        if (d < distance) {
            distance = d;
            nearest = i;
        }
    }
    return nearest;
}

QVariantList TimelineItem::headers() const
{
    return m_headers;
}

QVariantList TimelineItem::dayMarks() const
{
    return m_dayMarks;
}

QVariantList TimelineItem::yearMarks()
{
    if (m_yearMarksValid)
        return m_yearMarks;
    m_yearMarksValid = true;
    m_yearMarks.clear();
    const int count = m_assets ? m_assets->count() : 0;
    const qreal range = maxScroll();
    // In any other order a year comes up again and again.
    if (count == 0 || range <= 0 || !m_assets->chronological())
        return m_yearMarks;
    const auto grid = gridFor(m_level);
    const qreal header = sectionsAt(m_level) == Sections::None ? 0 : m_headerHeight;
    int year = -1;
    for (int i = 0; i < count; ++i) {
        const int y = m_assets->monthKey(i) / 12;
        if (y == year)
            continue;
        year = y;
        const qreal scroll = grid->rect(i).top() - m_topInset - header;
        m_yearMarks.append(QVariantMap{{u"year"_s, year},
                                       {u"index"_s, i},
                                       {u"fraction"_s, std::clamp<qreal>(scroll / range, 0, 1)}});
    }
    return m_yearMarks;
}

qreal TimelineItem::scrollFraction() const
{
    const qreal range = maxScroll();
    return range > 0 ? m_scroll / range : 0;
}

qreal TimelineItem::tilesTop() const
{
    return tileRect(0).top();
}

qreal TimelineItem::contentBottom() const
{
    return gridFor(m_level)->contentHeight - m_bottomInset - m_scroll;
}

bool TimelineItem::moving() const
{
    return m_moving;
}

QColor TimelineItem::ambientColor() const
{
    return m_ambientColor;
}

std::shared_ptr<const TimelineGrid> TimelineItem::gridFor(int level) const
{
    auto &cached = m_grids[size_t(level)];
    if (cached)
        return cached;

    auto grid = std::make_shared<TimelineGrid>();
    const int count = m_assets ? m_assets->count() : 0;
    const int columns = kColumns[size_t(level)];
    const qreal gap = columns >= 18 ? 1 : columns >= 12 ? std::max<qreal>(1, m_spacing / 2) : m_spacing;
    const qreal available = std::max<qreal>(1, width() - m_leftInset - m_rightInset);
    const qreal target = std::max<qreal>(1, (available - gap * (columns - 1)) / columns);
    const Sections sections = sectionsAt(level);
    const qreal header = sections == Sections::None ? 0 : m_headerHeight;
    const bool mosaic = mosaicAt(level);
    grid->nominal = target;
    grid->rowOf.resize(size_t(count));
    grid->x.resize(size_t(count));
    grid->y.resize(size_t(count));
    grid->width.resize(size_t(count));
    grid->height.resize(size_t(count));

    const auto sectionKey = [&](int i) {
        switch (sections) {
        case Sections::Day:
            return m_assets->dayKey(i);
        case Sections::Month:
            return m_assets->monthKey(i);
        case Sections::None:
            break;
        }
        return 0;
    };
    // Extreme panoramas would otherwise collapse their row to a sliver.
    const auto ratio = [&](int i) { return std::clamp<qreal>(m_assets->aspectRatio(i), 0.25, 4); };

    qreal y = m_topInset;
    for (int section = 0; section < count;) {
        int end = section + 1;
        if (sections != Sections::None) {
            const int key = sectionKey(section);
            while (end < count && sectionKey(end) == key)
                ++end;
        } else {
            end = count;
        }
        y += header;
        if (mosaic) {
            placeMosaic(*grid, section, end, columns, target, gap, y, header > 0);
            y = grid->rows.back().y + grid->rows.back().height + gap;
            section = end;
            continue;
        }
        for (int first = section; first < end;) {
            int last = first;
            qreal height = target;
            if (m_justified) {
                qreal sum = 0;
                while (last < end) {
                    sum += ratio(last++);
                    if (sum * target + gap * (last - first - 1) >= available)
                        break;
                }
                height = std::min(target, (available - gap * (last - first - 1)) / sum);
            } else {
                last = std::min(end, first + columns);
            }
            qreal x = m_leftInset;
            for (int i = first; i < last; ++i) {
                const qreal w = m_justified ? ratio(i) * height : target;
                const auto at = size_t(i);
                grid->x[at] = float(x);
                grid->y[at] = float(y);
                grid->width[at] = float(w);
                grid->height[at] = float(height);
                grid->rowOf[at] = int(grid->rows.size());
                x += w + gap;
            }
            grid->rows.push_back({first, last - 1, y, height, first == section && header > 0});
            y += height + gap;
            first = last;
        }
        section = end;
    }
    grid->contentHeight = (count > 0 ? y - gap : m_topInset) + m_bottomInset;
    cached = std::move(grid);
    return cached;
}

void TimelineItem::placeMosaic(TimelineGrid &grid, int first, int end, int columns, qreal cell, qreal gap, qreal top,
                               bool header) const
{
    struct Span
    {
        int w;
        int h;
    };
    // Deterministic per asset, so the mosaic stays the same between runs and zoom levels.
    const auto chance = [](int index, quint32 salt) {
        return double((quint32(index) * 2654435761u ^ salt) * 2246822519u >> 8) / double(1u << 24);
    };
    const int sectionSize = end - first;
    int lastFeature = -100;
    const auto spanFor = [&](int index) -> Span {
        const int local = index - first;
        const qreal ratio = m_assets->aspectRatio(index);
        const bool roomy = columns >= 3 && sectionSize >= 4 && local - lastFeature >= 5;
        if (roomy && ((local == 0 && chance(index, 1) < 0.65) || m_assets->isFavorite(index) || chance(index, 2) < 0.07)) {
            lastFeature = local;
            return {2, 2};
        }
        if (ratio >= 1.25 && chance(index, 3) < 0.3)
            return {std::min(2, columns), 1};
        if (ratio <= 0.8 && columns >= 3 && sectionSize >= 3 && chance(index, 4) < 0.2)
            return {1, 2};
        return {1, 1};
    };

    std::vector<std::vector<int>> cells; // tile index per cell, -1 when free
    const auto ensureRows = [&](size_t rows) {
        while (cells.size() < rows)
            cells.emplace_back(size_t(columns), -1);
    };
    const auto fits = [&](size_t row, int column, Span span) {
        if (column + span.w > columns)
            return false;
        ensureRows(row + size_t(span.h));
        for (size_t r = row; r < row + size_t(span.h); ++r) {
            for (int c = column; c < column + span.w; ++c) {
                if (cells[r][size_t(c)] >= 0)
                    return false;
            }
        }
        return true;
    };
    const qreal pitch = cell + gap;
    const auto place = [&](int index, size_t row, int column, Span span) {
        for (size_t r = row; r < row + size_t(span.h); ++r) {
            for (int c = column; c < column + span.w; ++c)
                cells[r][size_t(c)] = index;
        }
        const auto at = size_t(index);
        grid.x[at] = float(m_leftInset + column * pitch);
        grid.y[at] = float(top + qreal(row) * pitch);
        grid.width[at] = float(span.w * cell + (span.w - 1) * gap);
        grid.height[at] = float(span.h * cell + (span.h - 1) * gap);
    };

    // Each tile goes into the first free cell, so the mosaic reads in order; a span that does not
    // fit there shrinks rather than leaving a hole.
    size_t row = 0;
    int column = 0;
    std::vector<size_t> origins(static_cast<size_t>(sectionSize)); // the row each tile starts in
    for (int index = first; index < end; ++index) {
        while (true) {
            ensureRows(row + 1);
            if (column == columns) {
                ++row;
                column = 0;
            } else if (cells[row][size_t(column)] >= 0) {
                ++column;
            } else {
                break;
            }
        }
        Span span = spanFor(index);
        if (!fits(row, column, span))
            span = {span.w, 1};
        if (!fits(row, column, span))
            span = {1, span.h};
        if (!fits(row, column, span))
            span = {1, 1};
        place(index, row, column, span);
        origins[size_t(index - first)] = row;
    }
    while (!cells.empty() && std::ranges::all_of(cells.back(), [](int v) { return v < 0; }))
        cells.pop_back();

    const size_t base = grid.rows.size();
    for (size_t r = 0; r < cells.size(); ++r)
        grid.rows.push_back({std::numeric_limits<int>::max(), -1, top + qreal(r) * pitch, cell, r == 0 && header});
    for (int index = first; index < end; ++index) {
        const size_t at = base + origins[size_t(index - first)];
        grid.rowOf[size_t(index)] = int(at);
        grid.rows[at].first = std::min(grid.rows[at].first, index);
        grid.rows[at].last = std::max(grid.rows[at].last, index);
    }
    // Rows covered entirely by tall tiles from above start no tile of their own.
    for (size_t r = base; r < grid.rows.size(); ++r) {
        if (grid.rows[r].last < 0) {
            grid.rows[r].first = grid.rows[r - 1].first;
            grid.rows[r].last = grid.rows[r - 1].last;
        }
    }
}

TimelineItem::Layout TimelineItem::layout() const
{
    return {gridFor(m_level), m_scroll};
}

QRectF TimelineItem::rectIn(const Layout &layout, int index)
{
    return layout.grid->rect(index).translated(0, -layout.scroll);
}

std::pair<int, int> TimelineItem::visibleRange(const Layout &layout, qreal margin) const
{
    const auto &rows = layout.grid->rows;
    if (rows.empty())
        return {0, -1};
    // One row back for tiles reaching down from the row above.
    const int top = std::max(0, layout.grid->rowAt(layout.scroll - margin) - 1);
    const int bottom = layout.grid->rowAt(layout.scroll + height() + margin);
    int first = rows[size_t(top)].first;
    int last = rows[size_t(top)].last;
    for (int r = top + 1; r <= bottom; ++r) {
        first = std::min(first, rows[size_t(r)].first);
        last = std::max(last, rows[size_t(r)].last);
    }
    return {first, last};
}

int TimelineItem::indexAt(const Layout &layout, QPointF position) const
{
    const auto &grid = *layout.grid;
    if (grid.rows.empty())
        return 0;
    const QPointF content(position.x(), position.y() + layout.scroll);
    const int row = grid.rowAt(content.y());
    const TimelineGrid::Row &above = grid.rows[size_t(std::max(0, row - 1))];
    const int last = grid.rows[size_t(row)].last;
    int nearest = grid.rows[size_t(row)].first;
    for (int i = std::min(above.first, nearest); i <= last; ++i) {
        const QRectF r = grid.rect(i);
        if (r.contains(content))
            return i;
        if (r.top() <= content.y() && r.bottom() >= content.y() && r.left() <= content.x())
            nearest = i;
    }
    return nearest;
}

qreal TimelineItem::maxScroll() const
{
    return std::max<qreal>(0, gridFor(m_level)->contentHeight - height());
}

int TimelineItem::topIndexAt(qreal scroll) const
{
    const auto grid = gridFor(m_level);
    const int row = grid->rowAt(scroll + m_topInset);
    return row < 0 ? -1 : grid->rows[size_t(row)].first;
}

void TimelineItem::invalidateLayout()
{
    // Keep the photo at the top edge in place across the relayout, unless the view is at the very
    // top, where it should stay.
    const int anchor = m_topIndex;
    const auto &old = m_grids[size_t(m_level)];
    const bool keep = m_scroll > 0 && old && m_assets && size_t(anchor) < old->rowOf.size() && anchor < m_assets->count();
    const qreal offset = keep ? old->rect(anchor).top() - m_scroll : 0;

    m_grids.fill(nullptr);
    m_morphProgress = 1;
    m_morphFrom = {};
    m_yearMarksValid = false;
    if (keep)
        setScroll(gridFor(m_level)->rect(anchor).top() - offset);
    else
        setScroll(m_scroll);
    update();
    emit layoutChanged();
    emit yearMarksChanged();
}

void TimelineItem::setScroll(qreal scroll)
{
    const qreal clamped = std::clamp<qreal>(scroll, 0, maxScroll());
    const bool changed = clamped != m_scroll;
    if (changed) {
        m_direction = clamped > m_scroll ? 1 : -1;
        m_lastScrollNs = m_clock.nsecsElapsed();
        setMoving(true);
    }
    m_scroll = clamped;
    const auto grid = gridFor(m_level);
    const int top = std::max(0, topIndexAt(m_scroll));
    if (top != m_topIndex) {
        m_topIndex = top;
        emit topIndexChanged();
    }
    m_topKey = m_assets ? m_assets->assetKey(m_topIndex) : -1;
    const int lastRow = grid->rowAt(m_scroll + height() - m_bottomInset);
    const int bottom = lastRow < 0 ? 0 : grid->rows[size_t(lastRow)].last;
    if (bottom != m_bottomIndex) {
        m_bottomIndex = bottom;
        emit bottomIndexChanged();
    }
    updateHeaders();
    emit scrolled();
}

void TimelineItem::updateHeaders()
{
    QVariantList headers;
    if (sectionsAt(m_level) != Sections::None) {
        const Layout target = layout();
        const auto &rows = target.grid->rows;
        const bool morphing = m_morphProgress < 1 && m_morphFrom.grid;
        const qreal t = easeOut(m_morphProgress);
        const bool month = sectionsAt(m_level) == Sections::Month;
        if (!rows.empty()) {
            const int first = target.grid->rowAt(m_scroll);
            const int last = target.grid->rowAt(m_scroll + height() + m_headerHeight);
            for (int r = first; r <= last; ++r) {
                const TimelineGrid::Row &row = rows[size_t(r)];
                if (!row.header)
                    continue;
                qreal y = row.y - m_headerHeight - m_scroll;
                if (morphing) {
                    const auto &from = *m_morphFrom.grid;
                    const TimelineGrid::Row &before = from.rows[size_t(from.rowOf[size_t(row.first)])];
                    y = (before.y - m_headerHeight - m_morphFrom.scroll) * (1 - t) + y * t;
                }
                headers.append(QVariantMap{{u"index"_s, row.first}, {u"y"_s, y}, {u"month"_s, month}});
            }
        }
    }
    if (!headers.isEmpty() || !m_headers.isEmpty()) {
        m_headers = std::move(headers);
        emit headersChanged();
    }

    QVariantList marks;
    m_dayShades.clear();
    if (m_markDays && mosaicAt(m_level) && m_assets) {
        const Layout target = layout();
        const auto [first, last] = visibleRange(target);
        const QRectF bounds = boundingRect();
        for (int i = first; i <= last && marks.size() < kMaxDayMarks; ++i) {
            if (i > 0 && m_assets->dayKey(i) == m_assets->dayKey(i - 1))
                continue;
            const QRectF rect = rectIn(target, i);
            if (!rect.intersects(bounds) || rect.width() < kDayMinTile || rect.y() + kDayLabelTop <= m_topInset)
                continue;
            marks.append(QVariantMap{{u"index"_s, i},
                                     {u"x"_s, rect.x()},
                                     {u"y"_s, rect.y()},
                                     {u"width"_s, rect.width()},
                                     {u"taken"_s, topMarksWidth(rect.width(), marksOf(i))}});
            m_dayShades.emplace_back(rect.x(), rect.y(), rect.width(), std::min(rect.height(), kDayShade));
        }
    }
    if (!marks.isEmpty() || !m_dayMarks.isEmpty()) {
        m_dayMarks = std::move(marks);
        emit dayMarksChanged();
    }
}

bool TimelineItem::updateAmbient(qreal dt)
{
    if (!m_assets || m_assets->count() == 0)
        return false;
    const auto [first, last] = visibleRange(layout());
    if (last < first)
        return false;
    const int stride = std::max(1, (last - first + 1) / kAmbientSamples);
    std::array<qreal, 3> target{0, 0, 0};
    int samples = 0;
    for (int i = first; i <= last; i += stride, ++samples) {
        const QColor color = m_assets->averageColor(i);
        target[0] += color.redF();
        target[1] += color.greenF();
        target[2] += color.blueF();
    }
    for (qreal &channel : target)
        channel /= samples;

    bool settling = false;
    if (m_ambient[0] < 0) {
        m_ambient = target;
    } else {
        const qreal ease = 1 - std::exp(-dt * 2.5);
        for (size_t c = 0; c < 3; ++c) {
            m_ambient[c] += (target[c] - m_ambient[c]) * ease;
            settling = settling || std::abs(target[c] - m_ambient[c]) > 0.002;
        }
    }
    const QColor color = QColor::fromRgbF(float(m_ambient[0]), float(m_ambient[1]), float(m_ambient[2]));
    if (color.rgb() != m_ambientColor.rgb()) {
        m_ambientColor = color;
        emit ambientColorChanged();
    }
    return settling;
}

void TimelineItem::setMoving(bool moving)
{
    if (m_moving == moving)
        return;
    m_moving = moving;
    emit movingChanged();
}

void TimelineItem::stopMotion()
{
    m_motion.stop();
}

void TimelineItem::zoom(int steps)
{
    zoomAt(steps, m_leftInset + (width() - m_leftInset - m_rightInset) / 2, height() / 2);
}

void TimelineItem::zoomAt(int steps, qreal x, qreal y)
{
    const int level = std::clamp(m_level + steps, 0, int(kColumns.size()) - 1);
    if (level == m_level || !m_assets || m_assets->count() == 0)
        return;
    m_morphProgress = 1;
    stopMotion();

    const QPointF anchor(x, std::clamp<qreal>(y, m_topInset, height()));
    const Layout from = layout();
    const int index = indexAt(from, anchor);
    const QRectF before = rectIn(from, index);
    const qreal fraction = (anchor.y() - before.top()) / before.height();

    m_level = level;
    const QRectF after = gridFor(level)->rect(index);
    m_morphFrom = from;
    m_morphProgress = 0;
    m_yearMarksValid = false;
    setScroll(after.top() + fraction * after.height() - anchor.y());
    update();
    emit zoomLevelChanged();
    emit yearMarksChanged();
}

QRectF TimelineItem::tileRect(int index) const
{
    if (!m_assets || index < 0 || index >= m_assets->count())
        return {};
    const Layout current = layout();
    // Who hears of new assets before the timeline does still finds the tiles of the ones before.
    if (size_t(index) >= current.grid->rowOf.size())
        return {};
    return rectIn(current, index);
}

void TimelineItem::reveal(int index)
{
    const QRectF rect = tileRect(index);
    if (rect.isNull())
        return;
    if (rect.top() < m_topInset)
        setScroll(m_scroll + rect.top() - m_topInset);
    else if (rect.bottom() > height() - m_bottomInset)
        setScroll(m_scroll + rect.bottom() - (height() - m_bottomInset));
    update();
}

void TimelineItem::scrollToIndex(int index, qreal offset)
{
    if (!m_assets || index < 0 || index >= m_assets->count())
        return;
    m_morphProgress = 1;
    stopMotion();
    setScroll(gridFor(m_level)->rect(index).top() - m_topInset - offset);
    update();
}

void TimelineItem::scrollToFraction(qreal fraction)
{
    m_morphProgress = 1;
    stopMotion();
    setScroll(std::clamp<qreal>(fraction, 0, 1) * maxScroll());
    update();
}

int TimelineItem::topIndexAtFraction(qreal fraction) const
{
    return topIndexAt(std::clamp<qreal>(fraction, 0, 1) * maxScroll());
}

void TimelineItem::fling(qreal velocity)
{
    m_morphProgress = 1;
    m_motion.fling(velocity);
    update();
}

void TimelineItem::resetStats()
{
    std::scoped_lock lock(m_frameMutex);
    m_frameCount = 0;
}

QVariantMap TimelineItem::stats()
{
    std::vector<qint64> intervals;
    qint64 last = 0;
    {
        std::scoped_lock lock(m_frameMutex);
        const size_t n = std::min(m_frameCount, m_frames.size());
        for (size_t i = 1; i < n; ++i) {
            const FrameSample &a = m_frames[(m_frameCount - n + i - 1) % m_frames.size()];
            const FrameSample &b = m_frames[(m_frameCount - n + i) % m_frames.size()];
            if (b.continued)
                intervals.push_back(b.time - a.time);
        }
        if (m_frameCount > 0)
            last = m_frames[(m_frameCount - 1) % m_frames.size()].time;
    }
    QVariantMap result{{u"tiles"_s, m_tilesDrawn.load()},
                       {u"textures"_s, m_texturesCached.load()},
                       {u"decoded"_s, m_assets && m_assets->loader() ? m_assets->loader()->decodedCount() : 0},
                       {u"idle"_s, m_clock.nsecsElapsed() - last > 500'000'000}};
    if (!intervals.empty()) {
        qint64 sum = 0;
        for (const qint64 v : intervals)
            sum += v;
        std::sort(intervals.begin(), intervals.end());
        const qint64 p99 = intervals[std::min(intervals.size() - 1, size_t(double(intervals.size()) * 0.99))];
        result.insert(u"fps"_s, 1e9 * double(intervals.size()) / double(sum));
        result.insert(u"p99"_s, double(p99) / 1e6);
        result.insert(u"worst"_s, double(intervals.back()) / 1e6);
    }
    return result;
}

void TimelineItem::recordFrame()
{
    std::scoped_lock lock(m_frameMutex);
    m_frames[m_frameCount % m_frames.size()] = {m_clock.nsecsElapsed(), m_previousFrameAnimating};
    m_previousFrameAnimating = m_frameAnimating.exchange(false);
    ++m_frameCount;
}

void TimelineItem::tick()
{
    const qint64 now = m_clock.nsecsElapsed();
    const qreal dt = m_lastTickNs < 0 ? 1.0 / 60 : std::clamp((now - m_lastTickNs) / 1e9, 0.0, 0.05);
    m_lastTickNs = now;
    bool active = false;

    if (m_morphProgress < 1) {
        m_morphProgress = std::min<qreal>(1, m_morphProgress + dt / kMorphSeconds);
        if (m_morphProgress >= 1)
            m_morphFrom = {};
        updateHeaders();
        active = true;
    }
    if (m_motion.active()) {
        setScroll(m_motion.advance(m_scroll, maxScroll(), dt));
        active = active || m_motion.active();
    }
    if (scrollSweep(dt))
        active = true;

    m_animating = active;
    const bool lingering = m_moving && now - m_lastScrollNs < kMovingLingerNs;
    if (m_moving && !active && !lingering)
        setMoving(false);
    // Easing colours and the moving flag need frames, but none of them is an animation to measure.
    const bool settling = updateAmbient(dt);
    if (active || lingering || settling)
        update();
    else
        m_lastTickNs = -1;
}

void TimelineItem::geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry)
{
    QQuickItem::geometryChange(newGeometry, oldGeometry);
    if (newGeometry.width() != oldGeometry.width()) {
        invalidateLayout();
    } else if (newGeometry.height() != oldGeometry.height()) {
        m_yearMarksValid = false;
        setScroll(m_scroll);
        update();
        emit yearMarksChanged();
    }
}

void TimelineItem::itemChange(ItemChange change, const ItemChangeData &value)
{
    if (change == ItemSceneChange) {
        disconnect(m_tickConnection);
        disconnect(m_frameConnection);
        if (value.window) {
            m_tickConnection = connect(value.window, &QQuickWindow::afterAnimating, this, &TimelineItem::tick);
            m_frameConnection = connect(value.window, &QQuickWindow::frameSwapped, this,
                                        &TimelineItem::recordFrame, Qt::DirectConnection);
        }
    }
    QQuickItem::itemChange(change, value);
}

bool TimelineItem::event(QEvent *event)
{
    if (event->type() == QEvent::NativeGesture) {
        auto *gesture = static_cast<QNativeGestureEvent *>(event);
        switch (gesture->gestureType()) {
        case Qt::BeginNativeGesture:
            m_pinch = 0;
            break;
        case Qt::ZoomNativeGesture:
            m_pinch += gesture->value();
            if (m_pinch > kPinchStep) {
                zoomAt(-1, gesture->position().x(), gesture->position().y());
                m_pinch = 0;
            } else if (m_pinch < -kPinchStep) {
                zoomAt(1, gesture->position().x(), gesture->position().y());
                m_pinch = 0;
            }
            break;
        default:
            break;
        }
        event->accept();
        return true;
    }
    return QQuickItem::event(event);
}

void TimelineItem::wheelEvent(QWheelEvent *event)
{
    event->accept();
    // Touchpads report gesture phases; wheels don't, even high-resolution ones that also send pixels.
    const bool touchpad = event->phase() != Qt::NoScrollPhase;
    const qreal pixels = event->pixelDelta().isNull() ? event->angleDelta().y() / 8.0 : event->pixelDelta().y();

    if (event->modifiers() & Qt::ControlModifier) {
        m_wheelZoom += touchpad ? int(pixels * 4) : event->angleDelta().y();
        while (m_wheelZoom >= 120) {
            zoomAt(-1, event->position().x(), event->position().y());
            m_wheelZoom -= 120;
        }
        while (m_wheelZoom <= -120) {
            zoomAt(1, event->position().x(), event->position().y());
            m_wheelZoom += 120;
        }
        return;
    }

    m_morphProgress = 1;
    setScroll(m_motion.wheel(*event, m_scroll, maxScroll(), height(), m_clock.nsecsElapsed()));
    update();
}

void TimelineItem::mousePressEvent(QMouseEvent *event)
{
    event->accept();
    forceActiveFocus(Qt::MouseFocusReason);
    if (event->button() == Qt::RightButton) {
        if (!m_assets || m_assets->count() == 0)
            return;
        const int index = indexAt(layout(), event->position());
        if (!rectIn(layout(), index).contains(event->position()))
            return;
        setSelectedIndex(index);
        emit menuRequested(index, event->position());
        return;
    }
    m_pressPosition = event->position();
    m_pointer = event->position();
    m_pressStoppedMotion = m_motion.active();
    stopMotion();
}

void TimelineItem::mouseMoveEvent(QMouseEvent *event)
{
    event->accept();
    if (!(event->buttons() & Qt::LeftButton))
        return;
    m_pointer = event->position();
    if (!m_sweeping) {
        if (!m_selection || !m_assets || m_assets->count() == 0
            || (m_pointer - m_pressPosition).manhattanLength() <= 6)
            return;
        // Only a sweep that begins on a photo picks; one from the room between months does not.
        const int from = indexAt(layout(), m_pressPosition);
        if (!rectIn(layout(), from).contains(m_pressPosition))
            return;
        m_sweeping = true;
        m_selection->beginSweep(from);
    }
    updateSweep();
    // The next frame scrolls if the sweep reaches an edge.
    update();
}

void TimelineItem::mouseReleaseEvent(QMouseEvent *event)
{
    event->accept();
    if (event->button() != Qt::LeftButton)
        return;
    if (m_sweeping) {
        m_sweeping = false;
        return;
    }
    if (m_pressStoppedMotion || !m_assets || m_assets->count() == 0)
        return;
    if ((event->position() - m_pressPosition).manhattanLength() > 6)
        return;
    const int index = indexAt(layout(), event->position());
    if (!rectIn(layout(), index).contains(event->position()))
        return;
    if (m_selection && (event->modifiers() & Qt::ShiftModifier))
        m_selection->extend(index);
    else if (m_selection && ((event->modifiers() & Qt::ControlModifier) || m_selection->active()))
        m_selection->toggle(index);
    else
        emit activated(index);
}

void TimelineItem::mouseDoubleClickEvent(QMouseEvent *event)
{
    event->accept();
    if (!m_assets || m_assets->count() == 0)
        return;
    const int index = indexAt(layout(), event->position());
    if (rectIn(layout(), index).contains(event->position()))
        emit opened(index);
}

void TimelineItem::keyPressEvent(QKeyEvent *event)
{
    switch (event->key()) {
    case Qt::Key_Plus:
    case Qt::Key_Equal:
        zoom(-1);
        break;
    case Qt::Key_Minus:
        zoom(1);
        break;
    case Qt::Key_PageDown:
    case Qt::Key_PageUp:
    case Qt::Key_Home:
    case Qt::Key_End: {
        m_morphProgress = 1;
        const qreal page = height() - m_topInset - m_bottomInset;
        const std::unordered_map<int, qreal> deltas{{Qt::Key_PageDown, page},
                                                    {Qt::Key_PageUp, -page},
                                                    {Qt::Key_Home, -1e12},
                                                    {Qt::Key_End, 1e12}};
        m_motion.glide(deltas.at(event->key()), m_scroll, maxScroll());
        update();
        break;
    }
    case Qt::Key_Left:
    case Qt::Key_Right:
    case Qt::Key_Up:
    case Qt::Key_Down: {
        if (!m_assets || m_assets->count() == 0)
            break;
        // The first press puts the cursor on the photo at the top.
        const int from = m_selectedIndex < m_assets->count() ? m_selectedIndex : -1;
        const int to = from < 0 ? m_topIndex : neighbourOf(from, event->key());
        if (m_selection && (event->modifiers() & Qt::ShiftModifier))
            m_selection->extend(to, from < 0 ? to : from);
        m_morphProgress = 1;
        stopMotion();
        setSelectedIndex(to);
        reveal(to);
        if (to != from && QAccessible::isActive())
            emit stepped();
        break;
    }
    default:
        QQuickItem::keyPressEvent(event);
        return;
    }
    event->accept();
}

QSGNode *TimelineItem::updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *)
{
    m_frameAnimating = m_animating;
    auto *node = static_cast<TimelineNode *>(oldNode);
    if (!node)
        node = new TimelineNode;
    ++node->frame_;
    if (std::exchange(m_retryMissing, false))
        node->forgetMissing();

    QQuickWindow *win = window();
    if (!m_assets || m_assets->count() == 0 || width() <= 0 || height() <= 0) {
        node->trim(0);
        node->setSwatches({});
        node->setWashes({}, m_checkColor);
        node->setShades({});
        node->setMarks(win, {});
        node->setChecks(win, {}, m_checkColor);
        node->hideFrame();
        return node;
    }

    ThumbnailLoader *loader = m_assets->loader();
    using Ready = std::vector<std::pair<ThumbnailKey, ThumbnailLoader::Decoded>>;
    for (auto &[key, decoded] : loader ? loader->takeReady() : Ready()) {
        if (node->uploadKeys.insert(key).second)
            node->uploads.emplace_back(key, std::move(decoded));
        else
            std::ranges::find(node->uploads, key, &TimelineNode::Upload::first)->second = std::move(decoded);
    }
    while (node->uploads.size() > kMaxPendingUploads) {
        node->uploadKeys.erase(node->uploads.front().first);
        node->uploads.pop_front();
    }
    // Until no tile shows them any more: the renderer compares the material of a tile that changes with that of others.
    std::vector<std::unique_ptr<QSGTexture>> replaced;
    QElapsedTimer budget;
    budget.start();
    const auto withinBudget = [&] { return budget.nsecsElapsed() < kTextureBudgetNs; };
    while (!node->uploads.empty() && withinBudget()) {
        // Newest first: those were requested for what is on screen now.
        auto [key, decoded] = std::move(node->uploads.back());
        node->uploads.pop_back();
        node->uploadKeys.erase(key);
        QSGTexture *texture = decoded.image.isNull()
            ? nullptr
            : win->createTextureFromImage(decoded.image, QQuickWindow::TextureCanUseAtlas);
        const TimelineNode::Thumb thumb{texture, node->frame_, decoded.shows};
        auto [it, inserted] = node->cacheFor(key).try_emplace(key, thumb);
        if (inserted)
            continue;
        if (texture == nullptr) {
            // Better the picture of before than none.
            it->second.shows = decoded.shows;
        } else if (it->second.texture != nullptr && it->second.shows.state == ThumbnailLoader::State::Final
                   && it->second.shows.version == decoded.shows.version) {
            delete texture;
        } else {
            // Tiles still showing the old texture are all given theirs again below, before anything is drawn.
            replaced.emplace_back(it->second.texture);
            it->second = thumb;
        }
    }
    if (!node->uploads.empty())
        QMetaObject::invokeMethod(this, &QQuickItem::update, Qt::QueuedConnection);

    const Layout target = layout();
    const bool morphing = m_morphProgress < 1 && m_morphFrom.grid;
    const qreal t = easeOut(m_morphProgress);
    auto [first, last] = visibleRange(target);
    if (morphing) {
        const auto [fromFirst, fromLast] = visibleRange(m_morphFrom);
        first = std::min(first, fromFirst);
        last = std::max(last, fromLast);
    }

    const QRectF bounds = boundingRect();
    std::vector<ThumbnailKey> wanted;
    std::unordered_set<ThumbnailKey> wantedSet;
    auto want = [&](ThumbnailKey key, quint32 version) {
        auto &cache = node->cacheFor(key);
        const auto it = cache.find(key);
        const bool current = it != cache.end() && it->second.shows.answers(version);
        if (!current && !node->uploadKeys.contains(key) && wantedSet.insert(key).second)
            wanted.push_back(key);
    };
    // Whether there is no better one to wait for, and the texture, which a stale one still is until replaced.
    auto use = [&](ThumbnailKey key, quint32 version) -> std::pair<bool, QSGTexture *> {
        auto &cache = node->cacheFor(key);
        auto it = cache.find(key);
        if (it == cache.end())
            return {false, nullptr};
        it->second.lastUsed = node->frame_;
        return {it->second.shows.answers(version), it->second.texture};
    };
    const qreal dpr = win->effectiveDevicePixelRatio();
    size_t largeUsed = 0;

    size_t used = 0;
    std::vector<std::pair<QRectF, QRgb>> swatches;
    bool texturesDeferred = false;
    QRectF selected;
    const bool picking = m_selection && m_selection->active();
    std::vector<QRectF> washes;
    std::vector<std::pair<QRectF, bool>> checks;
    std::vector<MarkQuad> marks;
    for (int i = first; i <= last; ++i) {
        QRectF rect = rectIn(target, i);
        if (morphing)
            rect = lerp(rectIn(m_morphFrom, i), rect, t);
        if (i == m_selectedIndex && i != m_hiddenIndex)
            selected = rect;
        if (i == m_hiddenIndex || !rect.intersects(bounds))
            continue;

        // The size is chosen for where the tile ends up, so a morph does not flip between sizes.
        const ThumbnailSize size = sizeFor(target.grid->rect(i), dpr);
        const bool small = size == ThumbnailSize::Small;
        const qint64 asset = m_assets->assetKey(i);
        const quint32 version = m_assets->version(i);
        const bool marked = std::min(rect.width(), rect.height()) >= kMarkedTile;
        if (picking) {
            const bool picked = m_selection->contains(asset);
            if (marked) {
                const QPointF corner = rect.bottomRight() - QPointF(kCheckMargin + kCheckSize, kCheckMargin + kCheckSize);
                checks.emplace_back(QRectF(corner, QSizeF(kCheckSize, kCheckSize)), picked);
            }
            if (picked) {
                const qreal inset = std::clamp(std::min(rect.width(), rect.height()) * 0.06, 1.5, 8.0);
                rect.adjust(inset, inset, -inset, -inset);
                washes.push_back(rect);
            }
        }
        if (marked)
            placeMarks(rect, marksOf(i), picking ? kCheckSize + kCheckGap : 0, marks);
        auto [found, texture] = use(thumbnailKey(asset, size), version);
        if (!found) {
            want(thumbnailKey(asset, size), version);
            // Any other size beats a placeholder, the nearest first.
            static constexpr std::array<std::array<ThumbnailSize, 2>, 3> kFallbacks{
                {{ThumbnailSize::Regular, ThumbnailSize::Large},
                 {ThumbnailSize::Large, ThumbnailSize::Small},
                 {ThumbnailSize::Regular, ThumbnailSize::Small}}};
            for (const ThumbnailSize other : kFallbacks[size_t(size)]) {
                if (!texture)
                    texture = use(thumbnailKey(asset, other), version).second;
            }
        } else if (size == ThumbnailSize::Large) {
            ++largeUsed;
        }
        if (!texture) {
            auto it = node->placeholders.find(asset);
            // The placeholder comes from the thumbhash, which changes with the rendition.
            if (it != node->placeholders.end() && it->second.shows.version != version) {
                replaced.emplace_back(it->second.texture);
                node->placeholders.erase(it);
                it = node->placeholders.end();
            }
            // Dense levels show thousands of tiles whose thumbnails follow within moments; a flat
            // colour serves there and spares the atlas thousands of short-lived textures.
            const bool create = it == node->placeholders.end() && !small;
            if (create && !withinBudget())
                texturesDeferred = true;
            if (create && withinBudget()) {
                const QImage image = m_assets->placeholder(i);
                QSGTexture *created = image.isNull()
                    ? nullptr
                    : win->createTextureFromImage(image, QQuickWindow::TextureCanUseAtlas);
                it = node->placeholders.emplace(asset, TimelineNode::Thumb{created, node->frame_, {version}}).first;
            }
            if (it != node->placeholders.end()) {
                it->second.lastUsed = node->frame_;
                texture = it->second.texture;
            }
        }
        if (!texture) {
            swatches.emplace_back(rect, m_assets->averageColor(i).rgb());
            continue;
        }

        QSGImageNode *tile = node->tile(win, used++, texture);
        tile->setTexture(texture);
        tile->setRect(rect);
        tile->setSourceRect(cropFor(texture->textureSize(), rect));
    }
    node->trim(used);
    replaced.clear();
    node->setSwatches(swatches);
    node->setWashes(washes, m_checkColor);
    node->setShades(m_dayShades);
    node->setMarks(win, marks);
    node->setChecks(win, checks, m_checkColor);
    if (texturesDeferred)
        QMetaObject::invokeMethod(this, &QQuickItem::update, Qt::QueuedConnection);
    if (selected.isValid() && selected.intersects(bounds))
        node->showFrame(win, selected, m_selectionColor);
    else
        node->hideFrame();

    // Prefetch one screen ahead in the direction of travel.
    const auto [aheadFirst, aheadLast] = visibleRange({target.grid, target.scroll + m_direction * height()});
    for (int i = aheadFirst; i <= aheadLast; ++i)
        want(thumbnailKey(m_assets->assetKey(i), sizeFor(target.grid->rect(i), dpr)), m_assets->version(i));
    if (loader)
        loader->request(wanted);

    node->evict(node->thumbs, std::max(kMinCachedTextures, used * 3));
    node->evict(node->large, std::max(kMinCachedLarge, largeUsed * 3));
    node->evict(node->placeholders, std::max(kMinCachedPlaceholders, (used + swatches.size()) * 3));
    m_tilesDrawn = int(used);
    m_texturesCached = int(node->thumbs.size() + node->large.size());
    return node;
}
