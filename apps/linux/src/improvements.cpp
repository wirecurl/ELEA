#include "improvements.h"

#include <QThreadPool>

#include <algorithm>
#include <chrono>
#include <utility>

using namespace std::chrono_literals;

namespace {

using elea::bridge::Improved;
using elea::bridge::Improvement;
using elea::bridge::ImprovementStart;
using elea::bridge::SubjectKind;

// Of a tile in pixels: enough for a screen of twice the density.
constexpr std::uint32_t kSide = 192;
// How long the settings may not change until the tiles are drawn with them.
constexpr auto kRest = 150ms;
// How strong one begins where nothing tells.
constexpr int kMiddle = 60;

Improvements::Kind toKind(Improvement improvement)
{
    switch (improvement) {
    case Improvement::Bluer:
        return Improvements::Kind::Bluer;
    case Improvement::Dramatic:
        return Improvements::Kind::Dramatic;
    case Improvement::Evening:
        return Improvements::Kind::Evening;
    default:
        return Improvements::Kind::Nothing;
    }
}

Improvement toBridge(Improvements::Kind kind)
{
    switch (kind) {
    case Improvements::Kind::Dramatic:
        return Improvement::Dramatic;
    case Improvements::Kind::Evening:
        return Improvement::Evening;
    case Improvements::Kind::Nothing:
    case Improvements::Kind::Bluer:
        break;
    }
    return Improvement::Bluer;
}

std::optional<Improvements::Unsuited> toUnsuited(elea::bridge::Unsuited unsuited)
{
    switch (unsuited) {
    case elea::bridge::Unsuited::White:
        return Improvements::Unsuited::White;
    case elea::bridge::Unsuited::Dark:
        return Improvements::Unsuited::Dark;
    case elea::bridge::Unsuited::Glowing:
        return Improvements::Unsuited::Glowing;
    case elea::bridge::Unsuited::NoBlue:
        return Improvements::Unsuited::NoBlue;
    case elea::bridge::Unsuited::NoClouds:
        return Improvements::Unsuited::NoClouds;
    case elea::bridge::Unsuited::OnlyBlue:
        return Improvements::Unsuited::OnlyBlue;
    case elea::bridge::Unsuited::Greenish:
        return Improvements::Unsuited::Greenish;
    default:
        return std::nullopt;
    }
}

} // namespace

Improvements::Improvements(QObject *parent)
    : QAbstractListModel(parent)
{
    m_rest.setSingleShot(true);
    m_rest.setInterval(kRest);
    connect(&m_rest, &QTimer::timeout, this, &Improvements::draw);
}

Improvements::~Improvements()
{
    stopSearch();
    if (m_stopped)
        *m_stopped = true;
}

int Improvements::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(m_rows.size());
}

QHash<int, QByteArray> Improvements::roleNames() const
{
    return {{KindRole, "kind"}, {PictureRole, "picture"}, {ChosenRole, "chosen"}, {UsableRole, "usable"}};
}

QVariant Improvements::data(const QModelIndex &index, int role) const
{
    if (!checkIndex(index, CheckIndexOption::IndexIsValid))
        return {};
    const Row &row = m_rows[size_t(index.row())];
    switch (role) {
    case KindRole:
        return QVariant::fromValue(row.kind);
    case PictureRole:
        return row.picture;
    case ChosenRole:
        return row.kind == m_laid;
    case UsableRole:
        return row.isUsable;
    default:
        return {};
    }
}

PhotoEditor *Improvements::editor() const
{
    return m_editor;
}

void Improvements::setEditor(PhotoEditor *editor)
{
    if (m_editor == editor)
        return;
    if (m_editor)
        m_editor->disconnect(this);
    m_editor = editor;
    if (m_editor) {
        connect(m_editor, &PhotoEditor::opened, this, &Improvements::reopen);
        connect(m_editor, &PhotoEditor::changed, this, &Improvements::follow);
        // It may be drawn from more colours by now, or from the light of the sensor.
        connect(m_editor, &PhotoEditor::developed, &m_rest, qOverload<>(&QTimer::start));
    }
    emit editorChanged();
    reopen();
}

bool Improvements::isActive() const
{
    return m_active;
}

void Improvements::setActive(bool active)
{
    if (m_active == active)
        return;
    m_active = active;
    emit activeChanged();
    draw();
}

bool Improvements::findsSky() const
{
    return m_findsSky;
}

void Improvements::setFindsSky(bool finds)
{
    if (m_findsSky == finds)
        return;
    m_findsSky = finds;
    emit findsSkyChanged();
    follow();
}

bool Improvements::offersSky() const
{
    return m_findsSky || m_sky;
}

Improvements::State Improvements::skyState() const
{
    return m_state;
}

Improvements::Part Improvements::part() const
{
    return offersSky() ? m_part : Part::Photo;
}

Improvements::State Improvements::state() const
{
    return part() == Part::Sky ? m_state : State::Unasked;
}

PhotoLibrary::Problem Improvements::problem() const
{
    return m_problem;
}

MaskTool::Full Improvements::full() const
{
    return m_full;
}

QList<int> Improvements::unsuited() const
{
    QList<int> reasons;
    if (part() == Part::Photo || !m_starts)
        return reasons;
    for (const ImprovementStart &start : *m_starts) {
        const auto reason = toUnsuited(start.unsuited);
        if (reason && !reasons.contains(int(*reason)))
            reasons.append(int(*reason));
    }
    return reasons;
}

int Improvements::row() const
{
    const auto row = std::ranges::find(m_rows, m_laid, &Row::kind);
    return m_laid == Kind::Nothing || row == m_rows.end() ? -1 : int(row - m_rows.begin());
}

Improvements::Kind Improvements::kind() const
{
    return m_laid;
}

int Improvements::strength() const
{
    return m_strength;
}

int Improvements::start() const
{
    const int start = startOf(m_laid);
    return start > 0 ? start : kMiddle;
}

int Improvements::mask() const
{
    return m_mask;
}

// 0 where it does not suit the photo or nobody knows yet.
int Improvements::startOf(Kind kind) const
{
    if (!m_starts)
        return 0;
    const auto start = std::ranges::find(*m_starts, kind, [](const ImprovementStart &start) { return toKind(start.improvement); });
    return start == m_starts->end() ? 0 : int(start->strength);
}

// Another photo, or none.
void Improvements::reopen()
{
    m_open = m_editor && m_editor->library() && m_editor->status() == PhotoEditor::Status::Ready;
    stopSearch();
    ++m_reading;
    if (m_stopped)
        *m_stopped = true;
    m_rest.stop();
    m_part = Part::Photo;
    m_sky.reset();
    m_starts.reset();
    m_state = State::Unasked;
    m_problem = PhotoLibrary::Problem::None;
    list();
    follow();
}

void Improvements::follow()
{
    if (!m_open)
        return;
    auto sky = std::make_shared<const rust::Box<elea::bridge::Improvable>>(
        m_editor->settings().improvable(SubjectKind::Sky));
    if ((*sky)->is_any() && !(m_sky && (*m_sky)->is_same(**sky))) {
        stopSearch();
        m_sky = std::move(sky);
        read();
    } else if (!m_sky && m_findsSky && m_state == State::Unasked) {
        search();
    }
    list();
}

void Improvements::search()
{
    // Tells the answers apart: one that nobody waits for any more comes, too.
    const auto asked = std::make_shared<PhotoLibrary::SubjectSearch>();
    m_state = State::Searching;
    *asked = m_editor->library()->findSubject(
        m_editor->key(), SubjectKind::Sky, [self = QPointer(this), asked](const PhotoLibrary::SubjectAnswer &answer) {
            if (self && self->m_running == *asked)
                self->setAnswer(answer);
        });
    m_running = *asked;
}

void Improvements::stopSearch()
{
    if (const auto running = std::exchange(m_running, nullptr))
        (*running)->stop();
}

void Improvements::setAnswer(const PhotoLibrary::SubjectAnswer &answer)
{
    m_running.reset();
    if (answer->state == elea::bridge::SubjectState::Found) {
        // The editor tells of it in turn.
        m_editor->learn(*answer->subject);
        return;
    }
    const bool isNone = answer->state == elea::bridge::SubjectState::NothingClear;
    m_state = isNone ? State::None : State::Failed;
    m_problem = toProblem(answer->error);
    list();
}

// Looks at the photo for what suits its sky.
void Improvements::read()
{
    m_starts.reset();
    m_state = State::Searching;
    PhotoLibrary *library = m_editor->library();
    library->workers().start([library, self = QPointer(this), sky = m_sky, room = m_editor->darkroom()->room(), reading = ++m_reading] {
        Starts starts;
        for (const ImprovementStart &start : (*room)->starts_on(**sky))
            starts.push_back(start);
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, reading, starts = std::move(starts)] {
                if (!self || self->m_reading != reading)
                    return;
                self->m_state = starts.empty() ? State::None : State::Found;
                self->m_starts = starts;
                self->list();
            },
            Qt::QueuedConnection);
    });
}

// What there is to choose from now, and what the photo has of it.
void Improvements::list()
{
    m_full = MaskTool::Full::Nothing;
    m_laid = Kind::Nothing;
    m_strength = 0;
    std::vector<Row> rows;
    if (m_open && part() == Part::Sky) {
        const elea::bridge::Editor &settings = m_editor->settings();
        const auto laid = settings.improvement(Improved::Sky);
        if (laid.strength > 0) {
            m_laid = toKind(laid.improvement);
            m_strength = int(laid.strength);
            m_mask = int(laid.mask);
        }
        const auto add = [&](Kind kind, int strength, bool isKnown) {
            Row row;
            if (const auto known = std::ranges::find(m_rows, kind, &Row::kind); known != m_rows.end())
                row = *known;
            row.kind = kind;
            row.isUsable = false;
            row.stage.reset();
            if (m_sky && isKnown) {
                auto made = settings.improved(**m_sky, toBridge(kind), std::uint32_t(strength));
                row.isUsable = made.full == elea::bridge::MaskFull::Nothing;
                if (row.isUsable)
                    row.stage = std::make_shared<const rust::Box<elea::bridge::Stage>>(std::move(made.stage));
                else
                    m_full = MaskTool::toFull(made.full);
            }
            rows.push_back(std::move(row));
        };
        add(Kind::Nothing, 0, true);
        for (const Improvement improvement : elea::bridge::improvements_of(Improved::Sky)) {
            const Kind kind = toKind(improvement);
            const int start = startOf(kind);
            if (kind == m_laid)
                add(kind, m_strength, true);
            else if (start > 0 || m_state == State::Searching)
                add(kind, start, start > 0);
        }
        if (rows.size() == 1)
            rows.clear();
    }
    if (std::ranges::equal(rows, m_rows, {}, &Row::kind, &Row::kind)) {
        m_rows = std::move(rows);
        if (!m_rows.empty())
            emit dataChanged(index(0), index(int(m_rows.size()) - 1));
    } else {
        beginResetModel();
        m_rows = std::move(rows);
        endResetModel();
    }
    if (!m_rows.empty())
        m_rest.start();
    emit changed();
}

// Draws the tiles that do not show the photo as it is by now.
void Improvements::draw()
{
    const auto room = m_open ? m_editor->darkroom()->room() : nullptr;
    if (!m_active || !room)
        return;
    std::vector<std::pair<Kind, Stage>> missing;
    for (const Row &row : m_rows) {
        if (row.stage && !(row.drawn && row.room == room && (*row.drawn)->is_same(**row.stage)))
            missing.emplace_back(row.kind, row.stage);
    }
    if (m_stopped)
        *m_stopped = true;
    if (missing.empty())
        return;
    m_stopped = std::make_shared<std::atomic_bool>(false);
    PhotoLibrary *library = m_editor->library();
    const elea::bridge::Library *bridge = &library->bridge();
    library->workers().start([bridge, library, self = QPointer(this), key = m_editor->key(), missing, room, stopped = m_stopped] {
        for (const auto &[kind, stage] : missing) {
            if (*stopped)
                return;
            QImage picture;
            try {
                picture = toQImage(bridge->stage_tile(key, **room, **stage, kSide));
            } catch (const rust::Error &) {
                // It can still be chosen without a picture.
                continue;
            }
            QMetaObject::invokeMethod(
                library, [self, stopped, kind, stage, room, picture] {
                    if (!self || *stopped)
                        return;
                    const auto row = std::ranges::find(self->m_rows, kind, &Row::kind);
                    if (row == self->m_rows.end())
                        return;
                    row->picture = picture;
                    row->drawn = stage;
                    row->room = room;
                    const QModelIndex index = self->index(int(row - self->m_rows.begin()));
                    emit self->dataChanged(index, index, {PictureRole});
                },
                Qt::QueuedConnection);
        }
    });
}

void Improvements::choosePart(Part part)
{
    m_part = part;
    if (this->part() == Part::Sky && m_state == State::Failed && m_open)
        search();
    list();
}

// With a strength of 0 the photo has none.
void Improvements::lay(Kind kind, int strength, bool held)
{
    m_editor->change([&](elea::bridge::Editor &editor) {
        editor.improve(**m_sky, toBridge(kind), std::uint32_t(strength), held);
    });
}

void Improvements::choose(int row)
{
    if (!m_open || row < 0 || row >= int(m_rows.size()) || !m_rows[size_t(row)].isUsable)
        return;
    const Kind kind = m_rows[size_t(row)].kind;
    const Kind before = m_laid;
    const bool isAgain = kind == before;
    if (isAgain || kind == Kind::Nothing)
        lay(before, 0, false);
    else
        lay(kind, startOf(kind), false);
    emit rearranged();
    if (isAgain && before != Kind::Nothing)
        emit takenAway(before);
}

void Improvements::setStrength(qreal strength)
{
    if (m_open && m_laid != Kind::Nothing)
        // At 0 nothing would tell any more which one it is.
        lay(m_laid, std::clamp(qRound(strength), 1, 100), true);
}
