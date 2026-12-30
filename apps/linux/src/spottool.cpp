#include "spottool.h"

#include <QThreadPool>
#include <QVariantMap>

#include <memory>
#include <utility>

using namespace Qt::StringLiterals;

namespace {

QPolygonF toPolygon(const rust::Vec<elea::bridge::Spot> &points, qreal scaling)
{
    QPolygonF polygon;
    polygon.reserve(qsizetype(points.size()));
    for (const elea::bridge::Spot &point : points)
        polygon.append(QPointF(point.x, point.y) * scaling);
    return polygon;
}

QList<QPolygonF> toPolygons(const rust::Vec<elea::bridge::Line> &lines, qreal scaling)
{
    QList<QPolygonF> polygons;
    polygons.reserve(qsizetype(lines.size()));
    for (const elea::bridge::Line &line : lines)
        polygons.append(toPolygon(line.points, scaling));
    return polygons;
}

QVariantList toList(const rust::Vec<elea::bridge::SpotTrail> &trails, qreal scaling)
{
    QVariantList list;
    for (const elea::bridge::SpotTrail &trail : trails) {
        QPolygonF points = toPolygon(trail.points, scaling);
        // Nothing would be drawn along a single one.
        if (points.size() == 1)
            points.append(points.first() + QPointF(0.01, 0));
        list.append(QVariantMap{{u"points"_s, points},
                                {u"width"_s, trail.width * scaling},
                                {u"outline"_s, QVariant::fromValue(toPolygons(trail.outline, scaling))}});
    }
    return list;
}

} // namespace

SpotTool::SpotTool(QObject *parent)
    : QObject(parent)
    , m_tool(elea::bridge::new_spot_tool())
{
}

PhotoEditor *SpotTool::editor() const
{
    return m_editor;
}

void SpotTool::setEditor(PhotoEditor *editor)
{
    if (m_editor == editor)
        return;
    if (m_editor)
        m_editor->disconnect(this);
    m_editor = editor;
    if (m_editor) {
        connect(m_editor, &PhotoEditor::changed, this, &SpotTool::follow);
        connect(m_editor, &PhotoEditor::opened, this, &SpotTool::forget);
        connect(m_editor, &PhotoEditor::leapt, this, [this] {
            m_tool->let_go();
            follow();
        });
    }
    forget();
}

// Another photo, or none.
void SpotTool::forget()
{
    m_tool->forget();
    follow();
}

void SpotTool::follow()
{
    m_found = m_editor && m_active ? m_tool->marks(m_editor->settings()) : elea::bridge::SpotMarks{};
    lay();
    emit changed();
    if (std::exchange(m_searching, isSearching()) != isSearching())
        emit searchingChanged();
    search();
}

void SpotTool::lay()
{
    m_marks.clear();
    const QSizeF frame = m_editor ? m_editor->frame() : QSizeF();
    for (const elea::bridge::SpotPlace &place : m_found.places) {
        m_marks.append(QVariantMap{{u"seen"_s, place.is_seen},
                                   {u"place"_s, QPointF(place.x, place.y) * m_scaling},
                                   {u"source"_s, QPointF(place.source_x, place.source_y) * m_scaling},
                                   {u"left"_s, qRound(100 * place.source_x / frame.width())},
                                   {u"top"_s, qRound(100 * place.source_y / frame.height())}});
    }
    m_outline = toPolygons(m_found.outline, m_scaling);
    m_sourceOutline = toPolygons(m_found.source, m_scaling);
    m_searched = toList(m_found.searched, m_scaling);
    m_drawn = toList(m_found.drawn, m_scaling);
}

// One after the other: a photo is known by what was found in it before.
void SpotTool::search()
{
    PhotoLibrary *library = m_editor ? m_editor->library() : nullptr;
    const auto room = m_editor ? m_editor->darkroom()->room() : nullptr;
    if (m_busy || !library || !room)
        return;
    const auto search =
        std::make_shared<const rust::Box<elea::bridge::SpotSearch>>(m_tool->search(m_editor->settings()));
    if (!(*search)->is_due())
        return;
    m_busy = true;
    library->workers().start([library, self = QPointer<SpotTool>(this), room, search] {
        const auto answer = std::make_shared<const rust::Box<elea::bridge::SpotAnswer>>((*search)->run(**room));
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, answer] {
                if (!self)
                    return;
                self->m_busy = false;
                self->change([&](elea::bridge::SpotTool &tool, elea::bridge::Editor &editor) {
                    tool.take(editor, **answer);
                });
            },
            Qt::QueuedConnection);
    });
}

bool SpotTool::isActive() const
{
    return m_active;
}

void SpotTool::setActive(bool active)
{
    if (m_active == active)
        return;
    m_active = active;
    follow();
}

qreal SpotTool::scaling() const
{
    return m_scaling;
}

void SpotTool::setScaling(qreal scaling)
{
    if (m_scaling == scaling)
        return;
    m_scaling = scaling;
    lay();
    emit changed();
}

int SpotTool::most()
{
    return int(elea::bridge::most_spots());
}

QVariantList SpotTool::marks() const
{
    return m_marks;
}

int SpotTool::chosen() const
{
    return m_editor ? m_tool->chosen(m_editor->settings()) : -1;
}

QList<QPolygonF> SpotTool::outline() const
{
    return m_outline;
}

QList<QPolygonF> SpotTool::sourceOutline() const
{
    return m_sourceOutline;
}

bool SpotTool::isChanging() const
{
    return m_found.is_changing;
}

QVariantList SpotTool::searched() const
{
    return m_searched;
}

QVariantList SpotTool::drawn() const
{
    return m_drawn;
}

bool SpotTool::isSearching() const
{
    return m_tool->is_searching();
}

qreal SpotTool::size() const
{
    return m_editor ? m_tool->size(m_editor->settings()) : 0;
}

bool SpotTool::copies() const
{
    return m_editor && m_tool->copies(m_editor->settings());
}

void SpotTool::setCopies(bool copies)
{
    change([copies](elea::bridge::SpotTool &tool, elea::bridge::Editor &editor) { tool.set_copies(editor, copies); });
}

bool SpotTool::isSizing() const
{
    return m_tool->is_sizing();
}

bool SpotTool::showsMarks() const
{
    return m_tool->shows();
}

void SpotTool::setShowsMarks(bool shows)
{
    m_tool->set_shows(shows);
    emit changed();
}

SpotTool::Notice SpotTool::notice() const
{
    switch (m_tool->notice()) {
    case elea::bridge::SpotNotice::Poor:
        return Notice::Poor;
    case elea::bridge::SpotNotice::NoPatch:
        return Notice::NoPatch;
    case elea::bridge::SpotNotice::Full:
        return Notice::Full;
    default:
        return Notice::Nothing;
    }
}

void SpotTool::choose(int index)
{
    if (!m_editor || index < 0)
        return;
    m_tool->choose(m_editor->settings(), std::uint32_t(index));
    follow();
}

void SpotTool::leave()
{
    m_tool->leave();
    follow();
}

void SpotTool::resize(qreal size)
{
    m_tool->resize(size);
    follow();
}

void SpotTool::settleSize()
{
    if (!m_editor || !m_tool->is_sizing())
        return;
    m_tool->settle_size(m_editor->settings());
    follow();
}

void SpotTool::remove(bool goesOn)
{
    change([goesOn](elea::bridge::SpotTool &tool, elea::bridge::Editor &editor) { tool.remove(editor, goesOn); });
}

void SpotTool::nudge(int right, int down, bool far)
{
    change([&](elea::bridge::SpotTool &tool, elea::bridge::Editor &editor) { tool.nudge(editor, right, down, far); });
}

bool SpotTool::dropLast()
{
    if (!m_tool->drop_last())
        return false;
    follow();
    return true;
}

SpotTool::Under SpotTool::under(QPointF at) const
{
    if (!m_editor || m_scaling <= 0)
        return Under::Outside;
    const QPointF point = at / m_scaling;
    switch (m_tool->under(m_editor->settings(), point.x(), point.y(), kReach / m_scaling)) {
    case elea::bridge::Under::Photo:
        return Under::Photo;
    case elea::bridge::Under::Mark:
        return Under::Mark;
    case elea::bridge::Under::Chosen:
        return Under::Chosen;
    case elea::bridge::Under::Source:
        return Under::Source;
    default:
        return Under::Outside;
    }
}

bool SpotTool::press(QPointF at)
{
    if (!m_editor || m_scaling <= 0)
        return false;
    const QPointF point = at / m_scaling;
    return m_tool->press(m_editor->settings(), point.x(), point.y(), kReach / m_scaling, m_scaling);
}

void SpotTool::goTo(QPointF at)
{
    if (m_scaling <= 0)
        return;
    const QPointF point = at / m_scaling;
    change([&](elea::bridge::SpotTool &tool, elea::bridge::Editor &editor) { tool.go_to(editor, point.x(), point.y()); });
}

void SpotTool::release(bool keeps)
{
    change([keeps](elea::bridge::SpotTool &tool, elea::bridge::Editor &editor) {
        if (keeps)
            tool.release(editor);
        else
            tool.cancel(editor);
    });
}

qreal SpotTool::radiusAt(QPointF at) const
{
    if (!m_editor || m_scaling <= 0)
        return 0;
    const QPointF point = at / m_scaling;
    return m_tool->radius_at(m_editor->settings(), point.x(), point.y()) * m_scaling;
}
