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

using elea::bridge::MaskFull;
using elea::bridge::MaskGrip;
using elea::bridge::MaskJoining;
using elea::bridge::MaskKind;
using elea::bridge::SubjectKind;

constexpr qreal kLeastBrush = 1;
constexpr qreal kGreatestBrush = 100;
// Upright, as most people are.
constexpr qreal kCutAspect = 0.75;

MaskTool::Kind toKind(MaskKind kind)
{
    switch (kind) {
    case MaskKind::Gradient:
        return MaskTool::Kind::Gradient;
    case MaskKind::Circle:
        return MaskTool::Kind::Circle;
    case MaskKind::Subject:
        return MaskTool::Kind::Subject;
    case MaskKind::Background:
        return MaskTool::Kind::Background;
    case MaskKind::Sky:
        return MaskTool::Kind::Sky;
    case MaskKind::AroundSky:
        return MaskTool::Kind::AroundSky;
    case MaskKind::Person:
        return MaskTool::Kind::Person;
    case MaskKind::AroundPerson:
        return MaskTool::Kind::AroundPerson;
    case MaskKind::Everyone:
        return MaskTool::Kind::Everyone;
    case MaskKind::AroundEveryone:
        return MaskTool::Kind::AroundEveryone;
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
    case MaskTool::Kind::Subject:
        return MaskKind::Subject;
    case MaskTool::Kind::Background:
        return MaskKind::Background;
    case MaskTool::Kind::Sky:
        return MaskKind::Sky;
    case MaskTool::Kind::AroundSky:
        return MaskKind::AroundSky;
    case MaskTool::Kind::Person:
        return MaskKind::Person;
    case MaskTool::Kind::AroundPerson:
        return MaskKind::AroundPerson;
    case MaskTool::Kind::Everyone:
        return MaskKind::Everyone;
    case MaskTool::Kind::AroundEveryone:
        return MaskKind::AroundEveryone;
    case MaskTool::Kind::Brush:
        break;
    }
    return MaskKind::Brush;
}

// What the server finds for a mask of this kind; nothing for one that is made by hand or of persons.
std::optional<SubjectKind> foundFor(MaskTool::Kind kind)
{
    switch (kind) {
    case MaskTool::Kind::Subject:
    case MaskTool::Kind::Background:
        return SubjectKind::Subject;
    case MaskTool::Kind::Sky:
    case MaskTool::Kind::AroundSky:
        return SubjectKind::Sky;
    case MaskTool::Kind::Gradient:
    case MaskTool::Kind::Circle:
    case MaskTool::Kind::Brush:
    case MaskTool::Kind::Person:
    case MaskTool::Kind::AroundPerson:
    case MaskTool::Kind::Everyone:
    case MaskTool::Kind::AroundEveryone:
        break;
    }
    return std::nullopt;
}

MaskTool::Joining toJoining(MaskJoining joining)
{
    switch (joining) {
    case MaskJoining::Subtract:
        return MaskTool::Joining::Subtract;
    case MaskJoining::Within:
        return MaskTool::Joining::Within;
    default:
        return MaskTool::Joining::Add;
    }
}

MaskJoining toBridge(MaskTool::Joining joining)
{
    switch (joining) {
    case MaskTool::Joining::Subtract:
        return MaskJoining::Subtract;
    case MaskTool::Joining::Within:
        return MaskJoining::Within;
    case MaskTool::Joining::Add:
        break;
    }
    return MaskJoining::Add;
}

MaskTool::Full toFull(MaskFull full)
{
    switch (full) {
    case MaskFull::Masks:
        return MaskTool::Full::Masks;
    case MaskFull::Parts:
        return MaskTool::Full::Parts;
    case MaskFull::Shapes:
        return MaskTool::Full::Shapes;
    case MaskFull::Subjects:
        return MaskTool::Full::Subjects;
    case MaskFull::OtherSubject:
        return MaskTool::Full::OtherSubject;
    default:
        return MaskTool::Full::Nothing;
    }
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

// How a shape is seen while another one is chosen: from where to where a gradient fades, or the edge of a circle.
QVariantList faintLines(MaskKind kind, const QList<QPointF> &lines)
{
    if (kind == MaskKind::Gradient && lines.size() == 6)
        return {QVariant::fromValue(lines.sliced(2, 2)), QVariant::fromValue(lines.sliced(4, 2))};
    if (kind != MaskKind::Circle || lines.isEmpty())
        return {};
    QList<QPointF> edge = lines.first(lines.size() / 2);
    edge.append(edge.front());
    return {QVariant::fromValue(edge)};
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

// The bridge has the alpha in the colours of an area.
QImage toTint(const elea::bridge::Image &area)
{
    QImage picture = toQImage(area);
    picture.reinterpretAsFormat(QImage::Format_RGBA8888_Premultiplied);
    return picture;
}

bool isOfPerson(MaskTool::Kind kind)
{
    return kind == MaskTool::Kind::Person || kind == MaskTool::Kind::AroundPerson;
}

} // namespace

MaskTool::MaskTool(QObject *parent)
    : QObject(parent)
{
    connect(&m_down, &HeldDown::letGo, this, &MaskTool::take);
}

MaskTool::~MaskTool()
{
    if (m_running)
        (*m_running)->stop();
}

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
        // What it was for may be gone.
        connect(m_editor, &PhotoEditor::leapt, this, &MaskTool::stopSearch);
        connect(m_editor, &PhotoEditor::saving, this, &MaskTool::stopSearch);
    }
    forget();
}

// Another photo, or none.
void MaskTool::forget()
{
    goOnWith(0);
    m_showsArea = false;
    letGo();
    stopSearch();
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
    m_shapes.clear();
    m_grips.clear();
    m_lines.clear();
    m_otherLines.clear();
    m_placed.clear();
    if (m_editor) {
        const elea::bridge::Editor &settings = m_editor->settings();
        for (const elea::bridge::MaskSummary &mask : settings.masks())
            m_masks.push_back(mask);
        m_room = settings.mask_room(std::uint32_t(std::clamp(m_picked, 0, std::max(int(m_masks.size()) - 1, 0))));
        if (has()) {
            for (const elea::bridge::ShapeSummary &shape : settings.shapes(place(), toBridge(joining())))
                m_shapes.push_back(shape);
            const QSizeF frame = m_editor->frame();
            const auto outline = [&](int shape) {
                return settings.mask_outline({std::uint32_t(chosen()), std::uint32_t(shape)}, frame.width() + frame.height());
            };
            for (int index = 0; index < int(m_shapes.size()); ++index) {
                if (index != shape())
                    m_otherLines.append(faintLines(m_shapes[size_t(index)].kind, toPoints(outline(index).lines)));
            }
            const elea::bridge::MaskOutline own = outline(shape());
            m_grips = toPoints(own.grips);
            m_lines = toPoints(own.lines);
        }
        if (m_persons) {
            const int joined = m_wanted->joining ? m_wanted->mask : -1;
            for (const elea::bridge::PlacedPerson &person : settings.place_persons(*m_persons->persons, joined, kCutAspect))
                m_placed.push_back(person);
        }
    }
    emit changed();
}

void MaskTool::goOnWith(int index, int shape)
{
    m_picked = index;
    m_pickedShape = shape;
    m_begun.reset();
    m_paints.reset();
}

elea::bridge::ShapePlace MaskTool::place() const
{
    return {std::uint32_t(std::max(chosen(), 0)), std::uint32_t(shape())};
}

const elea::bridge::MaskSummary *MaskTool::summary() const
{
    return has() ? &m_masks[size_t(chosen())] : nullptr;
}

const elea::bridge::ShapeSummary *MaskTool::shapeSummary() const
{
    return has() && size_t(shape()) < m_shapes.size() ? &m_shapes[size_t(shape())] : nullptr;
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
    return begins() ? m_begun->mask : std::min(m_picked, int(m_masks.size()) - 1);
}

bool MaskTool::begins() const
{
    // Again when that first stroke is undone.
    return m_begun && !m_begun->joining && m_begun->mask == int(m_masks.size()) && canAdd();
}

int MaskTool::shape() const
{
    if (beginsShape())
        return m_begun->shape;
    return has() ? std::clamp(m_pickedShape, 0, int(summary()->shapes) - 1) : 0;
}

bool MaskTool::beginsShape() const
{
    return m_begun && m_begun->joining && m_begun->mask < int(m_masks.size())
        && m_begun->shape == int(m_masks[size_t(m_begun->mask)].shapes);
}

QVariantList MaskTool::shapes() const
{
    QVariantList shapes;
    for (const elea::bridge::ShapeSummary &shape : m_shapes)
        shapes.append(QVariantMap{{u"kind"_s, QVariant::fromValue(toKind(shape.kind))},
                                  {u"joining"_s, QVariant::fromValue(toJoining(shape.joining))},
                                  {u"number"_s, shape.number},
                                  {u"around"_s, shape.is_around}});
    return shapes;
}

bool MaskTool::canAdd() const
{
    return full() == Full::Nothing;
}

MaskTool::Full MaskTool::full() const
{
    return toFull(m_room.mask);
}

MaskTool::Full MaskTool::shapesFull() const
{
    return toFull(m_room.shape);
}

MaskTool::Full MaskTool::copyFull() const
{
    return toFull(m_room.copy);
}

MaskTool::Full MaskTool::subjectFull() const
{
    return toFull(m_room.subject);
}

MaskTool::Full MaskTool::subjectShapesFull() const
{
    return toFull(m_room.shape_of_subject);
}

MaskTool::Full MaskTool::skyFull() const
{
    return toFull(m_room.sky);
}

MaskTool::Full MaskTool::skyShapesFull() const
{
    return toFull(m_room.shape_of_sky);
}

MaskTool::Full MaskTool::personFull() const
{
    return toFull(m_room.person);
}

MaskTool::Full MaskTool::personShapesFull() const
{
    return toFull(m_room.shape_of_person);
}

int MaskTool::most()
{
    return int(elea::bridge::most_masks());
}

int MaskTool::mostOfMask()
{
    return int(elea::bridge::most_mask_shapes());
}

int MaskTool::mostShapes()
{
    return int(elea::bridge::most_shapes());
}

MaskTool::Kind MaskTool::kind() const
{
    return shapeSummary() ? toKind(shapeSummary()->kind) : Kind::Brush;
}

MaskTool::Joining MaskTool::joining() const
{
    if (beginsShape())
        return *m_begun->joining;
    return shapeSummary() ? toJoining(shapeSummary()->joining) : Joining::Add;
}

void MaskTool::setJoining(Joining joining)
{
    if (has() && joining != this->joining())
        m_editor->change([&](elea::bridge::Editor &editor) { editor.join_shape(place(), toBridge(joining)); });
}

qreal MaskTool::feather() const
{
    return has() ? m_editor->settings().feather(place()) : 0;
}

void MaskTool::setFeather(qreal feather)
{
    if (has())
        m_editor->change([&](elea::bridge::Editor &editor) { editor.set_feather(place(), feather); });
}

bool MaskTool::isInverted() const
{
    return has() && summary()->inverted;
}

qreal MaskTool::low() const
{
    return has() ? summary()->low : 0;
}

qreal MaskTool::high() const
{
    return has() ? summary()->high : 100;
}

bool MaskTool::isButRange() const
{
    return has() && summary()->but_range;
}

void MaskTool::setButRange(bool isBut)
{
    if (has() && isBut != isButRange())
        m_editor->change([this](elea::bridge::Editor &editor) { editor.invert_mask_range(place().mask); });
}

bool MaskTool::isButColour() const
{
    return has() && summary()->but_colour;
}

void MaskTool::setButColour(bool isBut)
{
    if (hasColour() && isBut != isButColour())
        m_editor->change([this](elea::bridge::Editor &editor) { editor.invert_mask_colour(place().mask); });
}

bool MaskTool::hasColour() const
{
    return has() && summary()->has_colour;
}

QColor MaskTool::colour() const
{
    if (!hasColour())
        return {};
    const auto &[red, green, blue] = summary()->colour;
    return {red, green, blue};
}

qreal MaskTool::tolerance() const
{
    return hasColour() ? summary()->tolerance : usualTolerance();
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
    return shapeSummary() ? shapeSummary()->angle : 0;
}

QList<QPointF> MaskTool::grips() const
{
    return m_grips;
}

QList<QPointF> MaskTool::lines() const
{
    return m_lines;
}

QVariantList MaskTool::otherLines() const
{
    return m_otherLines;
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
    return m_erases && !begins() && !beginsShape();
}

void MaskTool::setErasing(bool erasing)
{
    m_erases = erasing;
    emit changed();
}

bool MaskTool::takesStroke() const
{
    return m_editor && chosen() >= 0 && m_editor->settings().takes_stroke(place());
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
    // Under it nobody to choose could be told from the rest.
    if (!m_active || !m_editor || isChoosing() || (!m_showsArea && !isReshaping()))
        return nullptr;
    if (m_stroke)
        return std::make_shared<const Area>(m_editor->settings().painted_area(**m_stroke));
    return has() ? std::make_shared<const Area>(m_editor->settings().area(std::uint32_t(chosen()))) : nullptr;
}

bool MaskTool::knowsSubject() const
{
    return m_editor && m_editor->settings().has_subject(SubjectKind::Subject);
}

bool MaskTool::knowsSky() const
{
    return m_editor && m_editor->settings().has_subject(SubjectKind::Sky);
}

bool MaskTool::knowsPerson() const
{
    return has() && summary()->is_of_person;
}

bool MaskTool::isChoosing() const
{
    return m_persons != nullptr;
}

bool MaskTool::choosesAround() const
{
    return isChoosing() && m_wanted->kind == Kind::AroundPerson;
}

QVariantList MaskTool::persons() const
{
    QVariantList persons;
    for (const elea::bridge::PlacedPerson &person : m_placed)
        persons.append(QVariantMap{{u"person"_s, person.person},
                                   // The server tells no more of them apart than there are letters.
                                   {u"letter"_s, QString(QChar(ushort(u'A' + persons.size())))},
                                   {u"free"_s, person.is_free},
                                   {u"across"_s, person.across},
                                   {u"cut"_s, QRectF(person.left, person.top, person.width, person.height)},
                                   {u"marked"_s, person.has_letter},
                                   {u"mark"_s, QPointF(person.x, person.y)}});
    return persons;
}

qreal MaskTool::cutAspect()
{
    return kCutAspect;
}

PhotoLibrary::PersonsAnswer MaskTool::found() const
{
    return m_persons;
}

bool MaskTool::isByKeys() const
{
    return m_down.isByKeys();
}

MaskTool::Search MaskTool::search() const
{
    return m_search;
}

MaskTool::Kind MaskTool::sought() const
{
    return m_sought;
}

PhotoLibrary::Problem MaskTool::searchProblem() const
{
    return m_searchProblem;
}

MaskTool::Full MaskTool::searchFull() const
{
    return m_searchFull;
}

void MaskTool::setSearch(Search search, PhotoLibrary::Problem problem, Full full)
{
    if (m_search == search && m_searchProblem == problem && m_searchFull == full)
        return;
    m_search = search;
    m_searchProblem = problem;
    m_searchFull = full;
    emit searchChanged();
}

void MaskTool::stopSearch()
{
    if (const auto running = std::exchange(m_running, nullptr))
        (*running)->stop();
    m_answer = {};
    m_wanted.reset();
    const bool wasChoosing = std::exchange(m_persons, nullptr) != nullptr;
    setSearch(Search::None);
    if (wasChoosing)
        follow();
}

int MaskTool::personAt(QPointF at) const
{
    if (!isChoosing())
        return -1;
    const int person = m_editor->settings().person_at(*m_persons->persons, at.x(), at.y());
    const auto placed = std::ranges::find(m_placed, std::int64_t(person), &elea::bridge::PlacedPerson::person);
    return placed == m_placed.end() ? -1 : int(placed - m_placed.begin());
}

void MaskTool::choosePerson(int index)
{
    if (!isChoosing() || index < 0 || index >= int(m_placed.size()) || !m_placed[size_t(index)].is_free)
        return;
    const auto chosen = m_persons->persons->subject_of(m_placed[size_t(index)].person);
    const Wanted wanted = *m_wanted;
    stopSearch();
    addFound(*chosen, wanted);
}

MaskTool::Full MaskTool::fullFor(const Wanted &wanted) const
{
    const elea::bridge::MaskRoom room = m_editor->settings().mask_room(std::uint32_t(wanted.mask));
    if (isOfPerson(wanted.kind))
        return toFull(wanted.joining ? room.shape_of_person : room.person);
    const auto kind = foundFor(wanted.kind);
    if (!kind)
        return toFull(wanted.joining ? room.shape : room.mask);
    if (*kind == SubjectKind::Sky)
        return toFull(wanted.joining ? room.shape_of_sky : room.sky);
    return toFull(wanted.joining ? room.shape_of_subject : room.subject);
}

void MaskTool::begin(const Wanted &wanted)
{
    if (fullFor(wanted) == Full::Nothing && !looksFor(wanted))
        addWanted(wanted);
}

bool MaskTool::looksFor(const Wanted &wanted)
{
    const bool ofPerson = isOfPerson(wanted.kind);
    const auto kind = foundFor(wanted.kind);
    // Which person it is to be is asked each time, except for a mask that takes no other.
    const bool isKnown = ofPerson ? wanted.joining && m_masks[size_t(wanted.mask)].is_of_person
                                  : !kind || m_editor->settings().has_subject(*kind);
    if (isKnown || !m_editor->library())
        return false;
    stopSearch();
    m_wanted = wanted;
    m_sought = ofPerson ? Kind::Person : *kind == SubjectKind::Sky ? Kind::Sky : Kind::Subject;
    // Tells the answers apart: one that nobody waits for any more comes, too.
    const auto asked = std::make_shared<PhotoLibrary::SubjectSearch>();
    const auto done = [self = QPointer(this), asked](const auto &answer) {
        if (self && self->m_running == *asked)
            self->setAnswer(answer);
    };
    PhotoLibrary *library = m_editor->library();
    *asked = ofPerson ? library->findPersons(m_editor->key(), done) : library->findSubject(m_editor->key(), *kind, done);
    m_running = *asked;
    setSearch(Search::Running);
    return true;
}

void MaskTool::setAnswer(const PhotoLibrary::SubjectAnswer &answer)
{
    m_running.reset();
    m_answer = answer;
    take();
}

void MaskTool::setAnswer(const PhotoLibrary::PersonsAnswer &answer)
{
    m_running.reset();
    m_answer = answer;
    take();
}

// Goes on with the answer, though not while something is held: another mask would come under it, or a choice.
void MaskTool::take()
{
    if (!m_wanted || m_down.isAny())
        return;
    const auto answer = std::exchange(m_answer, {});
    if (const auto *found = std::get_if<PhotoLibrary::SubjectAnswer>(&answer))
        finish(**found);
    else if (const auto *persons = std::get_if<PhotoLibrary::PersonsAnswer>(&answer))
        finish(*persons);
}

void MaskTool::finish(const elea::bridge::SubjectAnswer &answer)
{
    const Wanted wanted = *std::exchange(m_wanted, std::nullopt);
    switch (answer.state) {
    case elea::bridge::SubjectState::Found:
        setSearch(Search::None);
        addFound(*answer.subject, wanted);
        break;
    case elea::bridge::SubjectState::NothingClear:
        setSearch(Search::NothingClear);
        break;
    case elea::bridge::SubjectState::Failed:
        setSearch(Search::Failed, toProblem(answer.error));
        break;
    default:
        setSearch(Search::None);
        break;
    }
}

void MaskTool::finish(const PhotoLibrary::PersonsAnswer &answer)
{
    const std::size_t count = answer->persons->count();
    // Others may have come since they were asked for.
    const Full full = fullFor(*m_wanted);
    if (answer->state == elea::bridge::SubjectState::Found && count > 1 && full == Full::Nothing) {
        m_persons = answer;
        follow();
        setSearch(Search::Choosing);
        return;
    }
    m_wanted.reset();
    if (answer->state == elea::bridge::SubjectState::Failed)
        setSearch(Search::Failed, toProblem(answer->error));
    else if (answer->state != elea::bridge::SubjectState::Found)
        setSearch(Search::None);
    else if (count > 1)
        setSearch(Search::NoRoom, PhotoLibrary::Problem::None, full);
    else
        setSearch(count == 1 ? Search::Alone : Search::NothingClear);
}

void MaskTool::addFound(const elea::bridge::FoundSubject &found, const Wanted &wanted)
{
    m_editor->darkroom()->learnSubject(found);
    m_editor->change([&found](elea::bridge::Editor &editor) { editor.use_subject(found); });
    // Others may have come since it was asked for.
    if (const Full full = fullFor(wanted); full != Full::Nothing) {
        setSearch(Search::NoRoom, PhotoLibrary::Problem::None, full);
        return;
    }
    addWanted(wanted);
    emit subjectAdded();
}

void MaskTool::addWanted(const Wanted &wanted)
{
    const auto [mask, shape] = m_editor->change([&wanted](elea::bridge::Editor &editor) {
        const MaskKind kind = toBridge(wanted.kind);
        return wanted.joining
            ? std::pair{wanted.mask, editor.add_shape(std::uint32_t(wanted.mask), kind, toBridge(*wanted.joining))}
            : std::pair{editor.add_mask(kind), 0};
    });
    if (mask < 0 || shape < 0)
        return;
    goOnWith(mask, shape);
    m_showsArea = true;
    follow();
}

void MaskTool::add(Kind kind)
{
    if (m_editor)
        begin({kind, 0, std::nullopt});
}

void MaskTool::beginBrush()
{
    if (!m_editor || !canAdd())
        return;
    goOnWith(int(m_masks.size()));
    m_begun = Begun{m_picked, 0, std::nullopt};
    m_showsArea = true;
    follow();
}

void MaskTool::addShape(Kind kind, Joining joining)
{
    if (has())
        begin({kind, chosen(), joining});
}

void MaskTool::beginShape(Joining joining)
{
    if (!has() || shapesFull() != Full::Nothing)
        return;
    goOnWith(chosen(), int(summary()->shapes));
    m_begun = Begun{m_picked, m_pickedShape, joining};
    m_showsArea = true;
    follow();
}

void MaskTool::choose(int index, int shape)
{
    if (index == chosen() && shape == this->shape())
        return;
    goOnWith(index, shape);
    follow();
}

void MaskTool::duplicate()
{
    if (!has() || copyFull() != Full::Nothing)
        return;
    const auto index = std::uint32_t(chosen());
    const int place = m_editor->change([index](elea::bridge::Editor &editor) { return editor.duplicate_mask(index); });
    if (place < 0)
        return;
    if (m_wanted && m_wanted->mask >= place)
        ++m_wanted->mask;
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
    if (m_wanted && m_wanted->joining && m_wanted->mask == index)
        stopSearch();
    else if (m_wanted && m_wanted->mask > index)
        --m_wanted->mask;
    goOnWith(std::max(index - 1, 0));
    m_editor->change([index](elea::bridge::Editor &editor) { editor.remove_mask(std::uint32_t(index)); });
}

void MaskTool::invert()
{
    if (has())
        m_editor->change([this](elea::bridge::Editor &editor) { editor.invert_mask(std::uint32_t(chosen())); });
}

void MaskTool::invertShape()
{
    if (has())
        m_editor->change([this](elea::bridge::Editor &editor) { editor.invert_shape(place()); });
}

void MaskTool::removeShape()
{
    if (!has() || shape() == 0) {
        remove();
        return;
    }
    const elea::bridge::ShapePlace gone = place();
    letGo();
    goOnWith(int(gone.mask), int(gone.shape) - 1);
    // One that has not begun is gone with that already.
    if (gone.shape < summary()->shapes)
        m_editor->change([gone](elea::bridge::Editor &editor) { editor.remove_shape(gone); });
    else
        follow();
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
        const elea::bridge::Spot edge = m_editor->settings().mask_edge(place(), at.x(), at.y());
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
        editor.drag_mask(place(), toBridge(grip), point.x(), point.y());
    });
}

void MaskTool::turn(qreal degrees)
{
    if (has())
        m_editor->change([&](elea::bridge::Editor &editor) { editor.turn_mask(place(), degrees); });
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
    m_stroke = m_editor->settings().begin_stroke(place(), toBridge(joining()), brush(), at.x(), at.y(), scaling);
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
    if (begins() || beginsShape())
        m_erases = false;
    if (keeps)
        m_editor->change([&](elea::bridge::Editor &editor) { return editor.add_stroke(*stroke); });
    else
        emit changed();
}

TintLayer::TintLayer(QQuickItem *parent)
    : QQuickItem(parent)
{
    setFlag(ItemHasContents);
}

bool TintLayer::isShown() const
{
    return !m_picture.isNull();
}

QImage TintLayer::picture() const
{
    return m_picture;
}

std::array<std::uint8_t, 4> TintLayer::channels() const
{
    return {std::uint8_t(m_color.red()), std::uint8_t(m_color.green()), std::uint8_t(m_color.blue()),
            std::uint8_t(m_color.alpha())};
}

void TintLayer::show(const QImage &picture)
{
    const bool wasShown = isShown();
    if (!wasShown && picture.isNull())
        return;
    m_picture = picture;
    update();
    if (wasShown != isShown())
        emit shownChanged();
}

QSGNode *TintLayer::updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *)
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

MaskAreaLayer::MaskAreaLayer(QQuickItem *parent)
    : TintLayer(parent)
{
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
    library->workers().start([library, self = QPointer<MaskAreaLayer>(this), area = m_area, room = m_room,
                              color = channels()] {
        const QImage picture = toTint((*room)->area(**area, color));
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

PersonLayer::PersonLayer(QQuickItem *parent)
    : TintLayer(parent)
{
}

void PersonLayer::componentComplete()
{
    TintLayer::componentComplete();
    connect(this, &PersonLayer::personChanged, this, &PersonLayer::draw);
    draw();
}

void PersonLayer::draw()
{
    const auto persons = m_tool ? m_tool->found() : nullptr;
    if (!persons || m_person < 0)
        return;
    PhotoLibrary *library = m_tool->editor()->library();
    library->workers().start([library, self = QPointer(this), persons, person = m_person, color = channels()] {
        const QImage picture = toTint(persons->persons->tint(std::uint32_t(person), color));
        QMetaObject::invokeMethod(
            library, [self, person, picture] {
                // Another one has their place once the photo was turned.
                if (self && self->m_person == person)
                    self->show(picture);
            },
            Qt::QueuedConnection);
    });
}
