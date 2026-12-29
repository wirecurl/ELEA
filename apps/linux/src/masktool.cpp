#include "masktool.h"

#include <QQuickWindow>
#include <QPolygonF>
#include <QSGImageNode>
#include <QThreadPool>
#include <QVariantMap>

#include <algorithm>
#include <array>
#include <cmath>
#include <utility>

using namespace Qt::StringLiterals;

namespace {

using elea::bridge::MaskGrip;
using elea::bridge::MaskKind;

constexpr qreal kLeastBrush = 1;
constexpr qreal kGreatestBrush = 100;

MaskTool::Kind toKind(MaskKind kind)
{
    switch (kind) {
    case MaskKind::Gradient:
        return MaskTool::Kind::Gradient;
    case MaskKind::Circle:
        return MaskTool::Kind::Circle;
    default:
        return MaskTool::Kind::Brush;
    }
}

MaskKind toBridge(MaskTool::Kind kind)
{
    switch (kind) {
    case MaskTool::Kind::Gradient:
        return MaskKind::Gradient;
    case MaskTool::Kind::Circle:
        return MaskKind::Circle;
    case MaskTool::Kind::Brush:
        break;
    }
    return MaskKind::Brush;
}

MaskGrip toBridge(MaskTool::Grip grip)
{
    switch (grip) {
    case MaskTool::Grip::From:
        return MaskGrip::From;
    case MaskTool::Grip::To:
        return MaskGrip::To;
    case MaskTool::Grip::Width:
        return MaskGrip::Width;
    case MaskTool::Grip::Height:
        return MaskGrip::Height;
    case MaskTool::Grip::Edge:
        return MaskGrip::Edge;
    case MaskTool::Grip::Turn:
        return MaskGrip::Turn;
    case MaskTool::Grip::None:
    case MaskTool::Grip::Whole:
        break;
    }
    return MaskGrip::Whole;
}

QList<QPointF> toPoints(const rust::Vec<elea::bridge::Spot> &spots)
{
    QList<QPointF> points;
    points.reserve(qsizetype(spots.size()));
    for (const elea::bridge::Spot &spot : spots)
        points.append({spot.x, spot.y});
    return points;
}

// How far a point is from the line between two others.
qreal distance(QPointF point, QPointF from, QPointF to)
{
    const QPointF way = to - from;
    const QPointF there = point - from;
    const qreal length = QPointF::dotProduct(way, way);
    const qreal part = length > 0 ? std::clamp(QPointF::dotProduct(there, way) / length, 0.0, 1.0) : 0;
    const QPointF off = there - way * part;
    return std::hypot(off.x(), off.y());
}

} // namespace

PhotoEditor *MaskTool::editor() const
{
    return m_editor;
}

void MaskTool::setEditor(PhotoEditor *editor)
{
    if (m_editor == editor)
        return;
    if (m_editor)
        m_editor->disconnect(this);
    m_editor = editor;
    if (m_editor) {
        connect(m_editor, &PhotoEditor::changed, this, &MaskTool::follow);
        connect(m_editor, &PhotoEditor::opened, this, &MaskTool::forget);
        connect(m_editor, &PhotoEditor::leapt, this, &MaskTool::letGo);
    }
    forget();
}

// Another photo, or none.
void MaskTool::forget()
{
    goOnWith(0);
    m_showsArea = false;
    letGo();
    follow();
}

// What was held may be gone, and another mask in its place.
void MaskTool::letGo()
{
    m_held = Grip::None;
    m_stroke.reset();
    m_reshaping = false;
}

void MaskTool::follow()
{
    m_masks.clear();
    m_grips.clear();
    m_lines.clear();
    if (m_editor) {
        for (const elea::bridge::MaskSummary &mask : m_editor->settings().masks())
            m_masks.push_back(mask);
        if (has()) {
            const QSizeF frame = m_editor->frame();
            const elea::bridge::MaskOutline outline =
                m_editor->settings().mask_outline(std::uint32_t(chosen()), frame.width() + frame.height());
            m_grips = toPoints(outline.grips);
            m_lines = toPoints(outline.lines);
        }
    }
    emit changed();
}

void MaskTool::goOnWith(int index)
{
    m_picked = index;
    m_begun = -1;
    m_paints.reset();
}

bool MaskTool::isActive() const
{
    return m_active;
}

void MaskTool::setActive(bool active)
{
    if (m_active == active)
        return;
    m_active = active;
    emit changed();
}

bool MaskTool::has() const
{
    return chosen() >= 0 && !begins();
}

QVariantList MaskTool::names() const
{
    QVariantList names;
    const auto add = [&names](Kind kind, std::uint32_t number) {
        names.append(QVariantMap{{u"kind"_s, QVariant::fromValue(kind)}, {u"number"_s, number}});
    };
    std::uint32_t brushes = 0;
    for (const elea::bridge::MaskSummary &mask : m_masks) {
        add(toKind(mask.kind), mask.number);
        if (mask.kind == MaskKind::Brush)
            ++brushes;
    }
    if (begins())
        add(Kind::Brush, brushes + 1);
    return names;
}

int MaskTool::chosen() const
{
    return begins() ? m_begun : std::min(m_picked, int(m_masks.size()) - 1);
}

bool MaskTool::begins() const
{
    // Again when that first stroke is undone.
    return m_begun == int(m_masks.size()) && canAdd();
}

bool MaskTool::canAdd() const
{
    return int(m_masks.size()) < most();
}

int MaskTool::most()
{
    return int(elea::bridge::most_masks());
}

MaskTool::Kind MaskTool::kind() const
{
    return has() ? toKind(m_masks[size_t(chosen())].kind) : Kind::Brush;
}

bool MaskTool::isInverted() const
{
    return has() && m_masks[size_t(chosen())].inverted;
}

qreal MaskTool::low() const
{
    return has() ? m_masks[size_t(chosen())].low : 0;
}

qreal MaskTool::high() const
{
    return has() ? m_masks[size_t(chosen())].high : 100;
}

bool MaskTool::hasColour() const
{
    return has() && m_masks[size_t(chosen())].has_colour;
}

QColor MaskTool::colour() const
{
    if (!hasColour())
        return {};
    const auto &[red, green, blue] = m_masks[size_t(chosen())].colour;
    return {red, green, blue};
}

qreal MaskTool::tolerance() const
{
    return hasColour() ? m_masks[size_t(chosen())].tolerance : usualTolerance();
}

void MaskTool::setTolerance(qreal tolerance)
{
    if (hasColour())
        m_editor->change(
            [&](elea::bridge::Editor &editor) { editor.set_mask_tolerance(std::uint32_t(chosen()), tolerance); });
}

qreal MaskTool::usualTolerance()
{
    return elea::bridge::new_tolerance();
}

qreal MaskTool::angle() const
{
    return has() ? m_masks[size_t(chosen())].angle : 0;
}

QList<QPointF> MaskTool::grips() const
{
    return m_grips;
}

QList<QPointF> MaskTool::lines() const
{
    return m_lines;
}

bool MaskTool::isPainting() const
{
    return chosen() >= 0 && m_paints.value_or(kind() == Kind::Brush);
}

void MaskTool::setPainting(bool painting)
{
    if (isPainting() == painting)
        return;
    m_paints = painting;
    emit changed();
}

qreal MaskTool::brushSize() const
{
    return m_size;
}

void MaskTool::setBrushSize(qreal size)
{
    m_size = std::clamp(size, kLeastBrush, kGreatestBrush);
    emit changed();
}

qreal MaskTool::softness() const
{
    return m_softness;
}

void MaskTool::setSoftness(qreal softness)
{
    m_softness = std::clamp(softness, 0.0, 100.0);
    emit changed();
}

bool MaskTool::isErasing() const
{
    // There is nothing to erase yet.
    return m_erases && !begins();
}

void MaskTool::setErasing(bool erasing)
{
    m_erases = erasing;
    emit changed();
}

bool MaskTool::takesStroke() const
{
    return m_editor && chosen() >= 0 && m_editor->settings().takes_stroke(std::uint32_t(chosen()));
}

bool MaskTool::showsArea() const
{
    return m_showsArea;
}

void MaskTool::setShowsArea(bool shows)
{
    if (m_showsArea == shows)
        return;
    m_showsArea = shows;
    emit changed();
}

bool MaskTool::isReshaping() const
{
    return m_reshaping || m_stroke;
}

void MaskTool::setReshaping(bool reshaping)
{
    if (m_reshaping == reshaping)
        return;
    m_reshaping = reshaping;
    emit changed();
}

std::shared_ptr<const rust::Box<elea::bridge::MaskArea>> MaskTool::area() const
{
    using Area = rust::Box<elea::bridge::MaskArea>;
    if (!m_active || !m_editor || (!m_showsArea && !isReshaping()))
        return nullptr;
    if (m_stroke)
        return std::make_shared<const Area>(m_editor->settings().painted_area(**m_stroke));
    return has() ? std::make_shared<const Area>(m_editor->settings().area(std::uint32_t(chosen()))) : nullptr;
}

void MaskTool::add(Kind kind)
{
    if (!m_editor || !canAdd())
        return;
    const int place = m_editor->change([kind](elea::bridge::Editor &editor) { return editor.add_mask(toBridge(kind)); });
    if (place < 0)
        return;
    goOnWith(place);
    m_showsArea = true;
    follow();
}

void MaskTool::beginBrush()
{
    if (!m_editor || !canAdd())
        return;
    goOnWith(int(m_masks.size()));
    m_begun = m_picked;
    m_showsArea = true;
    follow();
}

void MaskTool::choose(int index)
{
    if (index == chosen())
        return;
    goOnWith(index);
    follow();
}

void MaskTool::duplicate()
{
    if (!has() || !canAdd())
        return;
    const auto index = std::uint32_t(chosen());
    const int place = m_editor->change([index](elea::bridge::Editor &editor) { return editor.duplicate_mask(index); });
    if (place < 0)
        return;
    goOnWith(place);
    m_showsArea = true;
    follow();
}

void MaskTool::remove()
{
    if (!has())
        return;
    const int index = chosen();
    letGo();
    goOnWith(std::max(index - 1, 0));
    m_editor->change([index](elea::bridge::Editor &editor) { editor.remove_mask(std::uint32_t(index)); });
}

void MaskTool::invert()
{
    if (has())
        m_editor->change([this](elea::bridge::Editor &editor) { editor.invert_mask(std::uint32_t(chosen())); });
}

void MaskTool::setRange(qreal low, qreal high)
{
    if (has())
        m_editor->change(
            [&](elea::bridge::Editor &editor) { editor.set_mask_range(std::uint32_t(chosen()), low, high); });
}

PhotoEditor::Picked MaskTool::pickColour(QPointF at)
{
    const auto room = has() ? m_editor->darkroom()->room() : nullptr;
    if (!room)
        return PhotoEditor::Picked::Beside;
    const auto pick = m_editor->change([&](elea::bridge::Editor &editor) {
        return editor.pick_mask_colour(**room, std::uint32_t(chosen()), at.x(), at.y());
    });
    return PhotoEditor::toPicked(pick);
}

void MaskTool::clearColour()
{
    if (has())
        m_editor->change([this](elea::bridge::Editor &editor) { editor.clear_mask_colour(std::uint32_t(chosen())); });
}

MaskTool::Grip MaskTool::lineAt(QPointF at, qreal reach) const
{
    if (!has() || m_lines.isEmpty())
        return Grip::None;
    if (kind() == Kind::Gradient) {
        constexpr std::array held{Grip::Whole, Grip::From, Grip::To};
        Grip closest = Grip::None;
        for (size_t line = 0; line < held.size(); ++line) {
            const auto first = qsizetype(2 * line);
            const qreal away = distance(at, m_lines[first], m_lines[first + 1]);
            if (away > reach)
                continue;
            reach = away;
            closest = held[line];
        }
        return closest;
    }
    const QList<QPointF> edge = m_lines.first(m_lines.size() / 2);
    for (qsizetype corner = 0; corner < edge.size(); ++corner) {
        if (distance(at, edge[corner], edge[(corner + 1) % edge.size()]) <= reach)
            return Grip::Edge;
    }
    return QPolygonF(edge).containsPoint(at, Qt::OddEvenFill) ? Grip::Whole : Grip::None;
}

void MaskTool::grab(Grip grip, QPointF point, QPointF at)
{
    if (!has() || grip == Grip::None)
        return;
    m_held = grip;
    m_off = point - at;
    setReshaping(true);
}

void MaskTool::grabLine(Grip grip, QPointF at)
{
    if (!has() || m_grips.size() < 3)
        return;
    QPointF point = m_grips.front();
    if (grip == Grip::Edge) {
        const elea::bridge::Spot edge = m_editor->settings().mask_edge(std::uint32_t(chosen()), at.x(), at.y());
        point = {edge.x, edge.y};
    } else if (grip == Grip::From || grip == Grip::To) {
        point = m_grips[grip == Grip::From ? 1 : 2];
    }
    grab(grip, point, at);
}

void MaskTool::drag(QPointF at)
{
    if (m_held != Grip::None)
        put(m_held, at + m_off);
}

void MaskTool::release()
{
    m_held = Grip::None;
    setReshaping(false);
    if (m_editor)
        m_editor->settle();
}

void MaskTool::put(Grip grip, QPointF point)
{
    if (!has() || grip == Grip::None)
        return;
    m_editor->change([&](elea::bridge::Editor &editor) {
        editor.drag_mask(std::uint32_t(chosen()), toBridge(grip), point.x(), point.y());
    });
}

void MaskTool::turn(qreal degrees)
{
    if (has())
        m_editor->change([&](elea::bridge::Editor &editor) { editor.turn_mask(std::uint32_t(chosen()), degrees); });
}

elea::bridge::Brush MaskTool::brush() const
{
    return {m_size, m_softness, isErasing()};
}

qreal MaskTool::radiusAt(QPointF at, qreal scaling) const
{
    if (!m_editor)
        return 0;
    return m_stroke ? (*m_stroke)->radius_at(at.x(), at.y(), scaling)
                    : elea::bridge::brush_radius(m_editor->settings(), brush(), at.x(), at.y(), scaling);
}

void MaskTool::beginStroke(QPointF at, qreal scaling)
{
    if (!isPainting() || !takesStroke())
        return;
    m_stroke = m_editor->settings().begin_stroke(std::uint32_t(chosen()), brush(), at.x(), at.y(), scaling);
    emit changed();
}

void MaskTool::goTo(QPointF at)
{
    if (!m_stroke)
        return;
    (*m_stroke)->go_to(at.x(), at.y());
    emit changed();
}

void MaskTool::endStroke(bool keeps)
{
    if (!m_stroke)
        return;
    const rust::Box<elea::bridge::Stroke> stroke = *std::exchange(m_stroke, std::nullopt);
    if (begins())
        m_erases = false;
    if (keeps)
        m_editor->change([&](elea::bridge::Editor &editor) { return editor.add_stroke(*stroke); });
    else
        emit changed();
}

MaskAreaLayer::MaskAreaLayer(QQuickItem *parent)
    : QQuickItem(parent)
{
    setFlag(ItemHasContents);
}

MaskTool *MaskAreaLayer::tool() const
{
    return m_tool;
}

void MaskAreaLayer::setTool(MaskTool *tool)
{
    if (m_tool == tool)
        return;
    if (m_tool)
        m_tool->disconnect(this);
    m_tool = tool;
    if (m_tool)
        connect(m_tool, &MaskTool::changed, this, &MaskAreaLayer::follow);
    follow();
    emit toolChanged();
}

bool MaskAreaLayer::isShown() const
{
    return !m_picture.isNull();
}

QImage MaskAreaLayer::picture() const
{
    return m_picture;
}

void MaskAreaLayer::follow()
{
    PhotoEditor *editor = m_tool ? m_tool->editor() : nullptr;
    const auto room = editor ? editor->darkroom()->room() : nullptr;
    const Area area = room ? m_tool->area() : nullptr;
    if (!area) {
        m_area.reset();
        show({});
        return;
    }
    if (m_area && m_room == room && (*area)->is_same(**m_area))
        return;
    m_area = area;
    m_room = room;
    draw();
}

// One after another, of which only the last matters: a pointer goes on faster than they are made.
void MaskAreaLayer::draw()
{
    if (std::exchange(m_busy, true)) {
        m_stale = true;
        return;
    }
    m_stale = false;
    PhotoLibrary *library = m_tool->editor()->library();
    const std::array<std::uint8_t, 4> color{std::uint8_t(m_color.red()), std::uint8_t(m_color.green()),
                                            std::uint8_t(m_color.blue()), std::uint8_t(m_color.alpha())};
    library->workers().start([library, self = QPointer<MaskAreaLayer>(this), area = m_area, room = m_room, color] {
        QImage picture = toQImage((*room)->area(**area, color));
        picture.reinterpretAsFormat(QImage::Format_RGBA8888_Premultiplied);
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, picture] {
                if (!self)
                    return;
                self->m_busy = false;
                if (self->m_area)
                    self->show(picture);
                if (self->m_stale && self->m_area)
                    self->draw();
            },
            Qt::QueuedConnection);
    });
}

void MaskAreaLayer::show(const QImage &picture)
{
    const bool wasShown = isShown();
    if (!wasShown && picture.isNull())
        return;
    m_picture = picture;
    update();
    if (wasShown != isShown())
        emit shownChanged();
}

QSGNode *MaskAreaLayer::updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *)
{
    auto *node = static_cast<QSGImageNode *>(oldNode);
    if (m_picture.isNull() || size().isEmpty()) {
        delete node;
        return nullptr;
    }
    if (!node) {
        node = window()->createImageNode();
        node->setOwnsTexture(true);
        node->setFiltering(QSGTexture::Linear);
    }
    node->setTexture(window()->createTextureFromImage(m_picture, QQuickWindow::TextureHasAlphaChannel));
    node->setRect(boundingRect());
    return node;
}
