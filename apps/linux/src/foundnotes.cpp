#include "foundnotes.h"

#include <QElapsedTimer>
#include <QFontMetricsF>
#include <QGuiApplication>
#include <QQuickWindow>
#include <QSGGeometryNode>
#include <QSGTextNode>
#include <QSGTransformNode>
#include <QSGVertexColorMaterial>

#include <algorithm>
#include <cmath>
#include <numeric>
#include <unordered_map>

namespace {

// Narrower tiles have no room for more than the beginning of a word.
constexpr qreal kMinTile = 80;
constexpr qreal kMargin = 9;
constexpr qreal kFoot = 7;
constexpr int kFontSize = 13;
// Darkens the foot of the photo, so the text stays readable on bright or busy ones.
constexpr qreal kShade = 58;
constexpr int kShadeAlpha = 200;
// The check mark while picking, which is at the same place.
constexpr qreal kCheckRoom = 26;
// Of a frame, for laying out text; what does not fit follows in the next ones.
constexpr qint64 kLayoutBudgetNs = 2'000'000;

struct Note final : QSGTransformNode
{
    qreal room = 0;
    QSizeF tile;
    quint64 edition = 0;
    bool used = false;
};

// Lives on the render thread and owns its notes, by the key of their photo.
struct NotesNode final : QSGNode
{
    std::unordered_map<qint64, Note *> notes;

    void trim()
    {
        std::erase_if(notes, [this](const auto &entry) {
            Note *note = entry.second;
            if (std::exchange(note->used, false))
                return false;
            removeChildNode(note);
            delete note;
            return true;
        });
    }
};

QSGNode *shadeNode(const QSizeF &tile)
{
    auto *node = new QSGGeometryNode;
    auto *geometry = new QSGGeometry(QSGGeometry::defaultAttributes_ColoredPoint2D(), 4);
    geometry->setDrawingMode(QSGGeometry::DrawTriangleStrip);
    const auto top = float(std::max(0.0, tile.height() - kShade));
    const auto bottom = float(tile.height());
    const auto right = float(tile.width());
    auto *v = geometry->vertexDataAsColoredPoint2D();
    v[0].set(0, top, 0, 0, 0, 0);
    v[1].set(right, top, 0, 0, 0, 0);
    v[2].set(0, bottom, 0, 0, 0, uchar(kShadeAlpha));
    v[3].set(right, bottom, 0, 0, 0, uchar(kShadeAlpha));
    node->setGeometry(geometry);
    auto *material = new QSGVertexColorMaterial;
    material->setFlag(QSGMaterial::Blending);
    node->setMaterial(material);
    node->setFlags(QSGNode::OwnsGeometry | QSGNode::OwnsMaterial);
    return node;
}

} // namespace

FoundNotes::FoundNotes(QQuickItem *parent)
    : QQuickItem(parent)
{
    setFlag(ItemHasContents);
}

TimelineItem *FoundNotes::timeline() const
{
    return m_timeline;
}

void FoundNotes::setTimeline(TimelineItem *timeline)
{
    if (m_timeline == timeline)
        return;
    if (m_timeline)
        disconnect(m_timeline, nullptr, this, nullptr);
    m_timeline = timeline;
    if (timeline) {
        connect(timeline, &TimelineItem::scrolled, this, &QQuickItem::update);
        connect(timeline, &TimelineItem::layoutChanged, this, &QQuickItem::update);
        connect(timeline, &TimelineItem::zoomLevelChanged, this, &QQuickItem::update);
        connect(timeline, &TimelineItem::hiddenIndexChanged, this, &QQuickItem::update);
        const auto follow = [this] {
            if (m_timeline->selection())
                connect(m_timeline->selection(), &Selection::activeChanged, this, &QQuickItem::update,
                        Qt::UniqueConnection);
            update();
        };
        connect(timeline, &TimelineItem::selectionChanged, this, follow);
        follow();
    }
    emit timelineChanged();
    update();
}

TileNotes *FoundNotes::source() const
{
    return m_source;
}

void FoundNotes::setSource(TileNotes *source)
{
    if (m_source == source)
        return;
    if (m_source)
        disconnect(m_source, nullptr, this, nullptr);
    m_source = source;
    if (source)
        connect(source, &TileNotes::notesChanged, this, &FoundNotes::renew);
    emit sourceChanged();
    renew();
}

QColor FoundNotes::color() const
{
    return m_color;
}

void FoundNotes::setColor(const QColor &color)
{
    if (m_color == color)
        return;
    m_color = color;
    emit colorChanged();
    renew();
}

QColor FoundNotes::foundColor() const
{
    return m_foundColor;
}

void FoundNotes::setFoundColor(const QColor &color)
{
    if (m_foundColor == color)
        return;
    m_foundColor = color;
    emit foundColorChanged();
    renew();
}

void FoundNotes::renew()
{
    ++m_edition;
    update();
}

void FoundNotes::itemChange(ItemChange change, const ItemChangeData &value)
{
    if (change == ItemDevicePixelRatioHasChanged)
        renew();
    QQuickItem::itemChange(change, value);
}

FoundNotes::Line FoundNotes::fitted(const QList<FoundPiece> &pieces, qreal room, const QFont &font,
                                    const QTextCharFormat &found)
{
    const QFontMetricsF plain(font);
    // A text by itself does not begin with where it is from.
    if (pieces.size() == 1 && !pieces.front().found)
        return {plain.elidedText(pieces.front().text, Qt::ElideRight, room), {}};
    QFont strong = font;
    strong.setWeight(QFont::Weight(found.fontWeight()));
    const QFontMetricsF bold(strong);
    const auto widthOf = [&](const FoundPiece &piece) {
        return (piece.found ? bold : plain).horizontalAdvance(piece.text);
    };

    const auto first = std::ranges::find_if(pieces, &FoundPiece::found);
    const qreal needed = first == pieces.end() ? 0 : widthOf(*first);
    // Where the text is from shows whole or not at all.
    const bool named = first != pieces.begin()
                       && needed + widthOf(pieces.front()) + plain.horizontalAdvance(u'…') <= room;
    const auto begin = pieces.begin() + (first != pieces.begin() && !named ? 1 : 0);
    const auto context = pieces.begin() + (first != pieces.begin() ? 1 : 0);
    const auto widthFrom = [&](auto from, auto to) {
        return std::accumulate(from, to, qreal(0),
                               [&](qreal sum, const FoundPiece &piece) { return sum + widthOf(piece); });
    };
    const qreal rest = std::max(0.0, room - needed - widthFrom(begin, context));
    // Each side takes half of the rest, and what the other one leaves of its half.
    const qreal before = widthFrom(context, first);
    const qreal after = first == pieces.end() ? 0 : widthFrom(first + 1, pieces.end());
    qreal beforeRoom = std::min(before, std::max(rest / 2, rest - after));

    Line line;
    const auto add = [&line, &found](const QString &text, bool isFound) {
        if (isFound && !text.isEmpty())
            line.found.append({int(line.text.size()), int(text.size()), found});
        line.text += text;
    };
    for (auto piece = begin; piece != first; ++piece) {
        const bool whole = piece < context || widthOf(*piece) <= beforeRoom;
        const Qt::TextElideMode mode = first == pieces.end() ? Qt::ElideRight : Qt::ElideLeft;
        const QString text = whole ? piece->text : plain.elidedText(piece->text, mode, beforeRoom);
        add(text, false);
        if (piece >= context)
            beforeRoom = std::max(0.0, beforeRoom - plain.horizontalAdvance(text));
    }
    qreal left = room - plain.horizontalAdvance(line.text);
    for (auto piece = first; piece != pieces.end(); ++piece) {
        const QFontMetricsF &metrics = piece->found ? bold : plain;
        const qreal width = metrics.horizontalAdvance(piece->text);
        if (width > left) {
            add(metrics.elidedText(piece->text, Qt::ElideRight, std::max(0.0, left)), piece->found);
            break;
        }
        add(piece->text, piece->found);
        left -= width;
    }
    return line;
}

QSGNode *FoundNotes::updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *)
{
    auto *node = static_cast<NotesNode *>(oldNode);
    if (!node)
        node = new NotesNode;
    const Assets *assets = m_timeline ? m_timeline->assets() : nullptr;
    if (!assets || !m_source || !m_source->hasNotes()) {
        node->trim();
        return node;
    }

    const qreal dpr = window()->effectiveDevicePixelRatio();
    const bool picking = m_timeline->selection() && m_timeline->selection()->active();
    QFont font = QGuiApplication::font();
    font.setPixelSize(kFontSize);
    font.setWeight(QFont::Medium);
    QTextCharFormat found;
    found.setForeground(m_foundColor);
    found.setFontWeight(QFont::Bold);

    QElapsedTimer budget;
    budget.start();
    bool deferred = false;
    for (int i = std::max(0, m_timeline->topIndex()); i < assets->count(); ++i) {
        const QRectF tile = m_timeline->tileRect(i);
        if (tile.top() >= height())
            break;
        if (i == m_timeline->hiddenIndex() || tile.width() < kMinTile || tile.bottom() <= 0)
            continue;
        const qint64 key = assets->assetKey(i);
        const QList<FoundPiece> pieces = m_source->noteOf(key);
        if (pieces.isEmpty())
            continue;
        const qreal room = tile.width() - 2 * kMargin - (picking ? kCheckRoom : 0);
        const auto known = node->notes.find(key);
        Note *note = known != node->notes.end() ? known->second : nullptr;
        if (note == nullptr || note->edition != m_edition || note->room != room || note->tile != tile.size()) {
            if (budget.nsecsElapsed() > kLayoutBudgetNs) {
                deferred = true;
                continue;
            }
            if (note != nullptr) {
                node->removeChildNode(note);
                delete note;
            }
            note = new Note;
            node->notes[key] = note;
            note->edition = m_edition;
            note->room = room;
            note->tile = tile.size();
            note->appendChildNode(shadeNode(tile.size()));
            const Line line = fitted(pieces, room, font, found);
            QTextLayout layout(line.text, font);
            QTextOption option;
            option.setWrapMode(QTextOption::NoWrap);
            layout.setTextOption(option);
            layout.setFormats(line.found);
            layout.beginLayout();
            QTextLine row = layout.createLine();
            row.setLineWidth(room);
            layout.endLayout();
            QSGTextNode *text = window()->createTextNode();
            text->setColor(m_color);
            text->addTextLayout({kMargin, std::round((tile.height() - kFoot - row.height()) * dpr) / dpr}, &layout);
            note->appendChildNode(text);
            node->appendChildNode(note);
        }
        note->used = true;
        QMatrix4x4 matrix;
        // On whole pixels, where letters stay sharp.
        matrix.translate(float(std::round(tile.x() * dpr) / dpr), float(std::round(tile.y() * dpr) / dpr));
        if (note->matrix() != matrix)
            note->setMatrix(matrix);
    }
    node->trim();
    if (deferred)
        QMetaObject::invokeMethod(this, &QQuickItem::update, Qt::QueuedConnection);
    return node;
}
