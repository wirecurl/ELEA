#include "improvements.h"

#include <QThreadPool>

#include <algorithm>
#include <chrono>
#include <utility>

using namespace std::chrono_literals;
using namespace Qt::StringLiterals;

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
    case Improvement::Brighter:
        return Improvements::Kind::Brighter;
    case Improvement::StandOut:
        return Improvements::Kind::StandOut;
    case Improvement::GreyAround:
        return Improvements::Kind::GreyAround;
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
    case Improvements::Kind::Brighter:
        return Improvement::Brighter;
    case Improvements::Kind::StandOut:
        return Improvement::StandOut;
    case Improvements::Kind::GreyAround:
        return Improvement::GreyAround;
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
    case elea::bridge::Unsuited::Alone:
        return Improvements::Unsuited::Alone;
    case elea::bridge::Unsuited::Colourless:
        return Improvements::Unsuited::Colourless;
    default:
        return std::nullopt;
    }
}

std::shared_ptr<const rust::Box<elea::bridge::Improvable>> share(rust::Box<elea::bridge::Improvable> subject)
{
    return std::make_shared<const rust::Box<elea::bridge::Improvable>>(std::move(subject));
}

} // namespace

void Improvements::Search::stop()
{
    if (const auto stopped = std::exchange(running, nullptr)) {
        (*stopped)->stop();
        state = State::Unasked;
    }
}

void Improvements::Search::retry()
{
    if (state == State::Failed)
        state = State::Unasked;
}

void Improvements::Search::end(elea::bridge::SubjectState ended, elea::bridge::ErrorKind error)
{
    running.reset();
    problem = toProblem(error);
    state = ended == elea::bridge::SubjectState::Found ? State::Found
        : ended == elea::bridge::SubjectState::NothingClear ? State::None
                                                            : State::Failed;
}

Improvements::State Improvements::Place::state() const
{
    return !starts ? State::Searching : starts->empty() ? State::None : State::Found;
}

Improvements::Improvements(QObject *parent)
    : QAbstractListModel(parent)
    , m_held(share(elea::bridge::no_improvable()))
{
    m_rest.setSingleShot(true);
    m_rest.setInterval(kRest);
    connect(&m_rest, &QTimer::timeout, this, &Improvements::draw);
}

Improvements::~Improvements()
{
    stopAll();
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

bool Improvements::findsPersons() const
{
    return m_findsPersons;
}

void Improvements::setFindsPersons(bool finds)
{
    if (m_findsPersons == finds)
        return;
    m_findsPersons = finds;
    emit findsPersonsChanged();
    follow();
}

bool Improvements::offersSky() const
{
    return m_findsSky || m_sky.subject;
}

bool Improvements::offersSubject() const
{
    return m_findsPersons || m_somebody.subject;
}

Improvements::State Improvements::skyState() const
{
    return m_sky.subject ? m_sky.state() : m_skySearch.state;
}

Improvements::State Improvements::subjectState() const
{
    if (m_somebody.subject)
        return m_somebody.state();
    if (!m_open || !m_findsPersons)
        return State::Unasked;
    if (!m_persons)
        // They wait for the search for the sky.
        return m_personsSearch.state == State::Failed ? State::Failed : State::Searching;
    return m_isFull ? State::Full : m_subjectSearch.state;
}

bool Improvements::isNobody() const
{
    return m_somebody.subject ? !(*m_somebody.subject)->is_of_persons() : m_persons && m_persons->persons->count() == 0;
}

QVariantList Improvements::people() const
{
    return m_people;
}

Improvements::Part Improvements::part() const
{
    const bool isOffered = m_part == Part::Sky ? offersSky() : m_part == Part::Subject && offersSubject();
    return isOffered ? m_part : Part::Photo;
}

Improvements::State Improvements::state() const
{
    switch (part()) {
    case Part::Sky:
        return skyState();
    case Part::Subject:
        return subjectState();
    case Part::Photo:
        break;
    }
    return State::Unasked;
}

PhotoLibrary::Problem Improvements::problem() const
{
    return (part() == Part::Sky ? m_skySearch : m_persons ? m_subjectSearch : m_personsSearch).problem;
}

const Improvements::Place &Improvements::place() const
{
    return part() == Part::Sky ? m_sky : m_somebody;
}

Improved Improvements::improved() const
{
    return part() == Part::Sky ? Improved::Sky : Improved::Subject;
}

MaskTool::Full Improvements::full() const
{
    return m_full;
}

QList<int> Improvements::unsuited() const
{
    QList<int> reasons;
    const auto &starts = place().starts;
    if (part() == Part::Photo || !starts)
        return reasons;
    for (const ImprovementStart &start : *starts) {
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
    const auto &starts = place().starts;
    if (!starts)
        return 0;
    const auto start = std::ranges::find(*starts, kind, [](const ImprovementStart &start) { return toKind(start.improvement); });
    return start == starts->end() ? 0 : int(start->strength);
}

// Nobody waits for any of it any more.
void Improvements::stopAll()
{
    for (Search *search : {&m_skySearch, &m_personsSearch, &m_subjectSearch}) {
        search->stop();
        *search = {};
    }
    if (m_stopped)
        *m_stopped = true;
}

// Another photo, or none.
void Improvements::reopen()
{
    m_open = m_editor && m_editor->library() && m_editor->status() == PhotoEditor::Status::Ready;
    stopAll();
    m_rest.stop();
    m_part = Part::Photo;
    for (Place *place : {&m_sky, &m_somebody})
        *place = {.reading = place->reading + 1};
    m_persons.reset();
    m_isAsked = false;
    m_held = share(elea::bridge::no_improvable());
    m_free.clear();
    m_isFull = false;
    list();
    follow();
}

void Improvements::follow()
{
    if (!m_open)
        return;
    followSky();
    followSomebody();
    list();
}

void Improvements::followSky()
{
    if (auto sky = share(m_editor->settings().improvable(SubjectKind::Sky)); (*sky)->is_any())
        read(&Improvements::m_sky, std::move(sky));
    if (m_sky.subject)
        m_skySearch.stop();
    else if (m_findsSky && m_skySearch.state == State::Unasked)
        search(&Improvements::m_skySearch, Part::Sky);
}

void Improvements::followSomebody()
{
    const elea::bridge::Editor &settings = m_editor->settings();
    if (auto laid = settings.improvement(Improved::Subject); laid.strength > 0)
        m_held = share(std::move(laid.subject));
    const auto nobody = elea::bridge::new_found_persons();
    auto whom = settings.for_whom(m_persons ? *m_persons->persons : *nobody, m_persons != nullptr, **m_held);
    m_free.assign(whom.free.begin(), whom.free.end());
    m_isFull = whom.is_full;
    read(&Improvements::m_somebody, whom.subject->is_any() ? share(std::move(whom.subject)) : nullptr);

    // The server is at one of them at a time anyway.
    if (m_findsPersons && m_personsSearch.state == State::Unasked && (m_isAsked || !m_skySearch.running))
        search(&Improvements::m_personsSearch, std::nullopt);
    if (m_somebody.subject || m_isFull)
        m_subjectSearch.stop();
    else if (m_isAsked && isNobody() && m_subjectSearch.state == State::Unasked)
        search(&Improvements::m_subjectSearch, Part::Subject);
}

// For one of the parts, or else for the persons.
void Improvements::search(Search Improvements::*which, std::optional<Part> part)
{
    // Tells the answers apart: one that nobody waits for any more comes, too.
    const auto asked = std::make_shared<PhotoLibrary::SubjectSearch>();
    const auto isAwaited = [which, asked](const Improvements *self) { return self && (self->*which).running == *asked; };
    PhotoLibrary *library = m_editor->library();
    if (part) {
        *asked = library->findSubject(m_editor->key(), *part == Part::Sky ? SubjectKind::Sky : SubjectKind::Subject,
                                      [self = QPointer(this), isAwaited, part](const PhotoLibrary::SubjectAnswer &answer) {
                                          if (isAwaited(self))
                                              self->setAnswer(*part, answer);
                                      });
    } else {
        *asked = library->findPersons(m_editor->key(),
                                      [self = QPointer(this), isAwaited](const PhotoLibrary::PersonsAnswer &answer) {
                                          if (isAwaited(self))
                                              self->setAnswer(answer);
                                      });
    }
    this->*which = {.running = *asked, .state = State::Searching};
}

void Improvements::setAnswer(Part part, const PhotoLibrary::SubjectAnswer &answer)
{
    (part == Part::Sky ? m_skySearch : m_subjectSearch).end(answer->state, answer->error);
    if (answer->state == elea::bridge::SubjectState::Found)
        // The editor tells of it in turn.
        m_editor->learn(*answer->subject);
    else
        follow();
}

void Improvements::setAnswer(const PhotoLibrary::PersonsAnswer &answer)
{
    m_personsSearch.end(answer->state, answer->error);
    if (answer->state == elea::bridge::SubjectState::Found) {
        m_persons = answer;
        m_editor->learn(*answer->persons);
    }
    follow();
}

// Looks at the photo for what suits this, unless that is known.
void Improvements::read(Place Improvements::*which, Improvable subject)
{
    Place &place = this->*which;
    if (subject && place.subject && (*subject)->is_same(**place.subject))
        return;
    place = {.subject = std::move(subject), .reading = place.reading + 1};
    if (!place.subject)
        return;
    PhotoLibrary *library = m_editor->library();
    library->workers().start([library, self = QPointer(this), which, subject = place.subject,
                              room = m_editor->darkroom()->room(), reading = place.reading] {
        Starts starts;
        for (const ImprovementStart &start : (*room)->starts_on(**subject))
            starts.push_back(start);
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, which, reading, starts = std::move(starts)] {
                if (!self || (self->*which).reading != reading)
                    return;
                (self->*which).starts = starts;
                self->list();
            },
            Qt::QueuedConnection);
    });
}

// Empty unless there is somebody to choose.
QVariantList Improvements::placePeople() const
{
    QVariantList people;
    if (part() != Part::Subject || m_free.size() < 2)
        return people;
    const elea::bridge::FoundPersons &persons = *m_persons->persons;
    const auto add = [&](std::size_t place, QVariantMap person) {
        const auto subject = persons.improvable(std::uint32_t(place));
        const Improvable &chosen = m_somebody.subject;
        // The server may have found all of them anew since.
        const bool isChosen = chosen
            && (subject->is_same(**chosen) || (subject->is_everyone() && (*chosen)->is_everyone()));
        person.insert({{u"place"_s, int(place)}, {u"free"_s, bool(m_free[place])}, {u"chosen"_s, isChosen}});
        people.append(person);
    };
    const std::size_t first = persons.has_everyone() ? 1 : 0;
    if (first > 0)
        add(0, {{u"everyone"_s, true}});
    char16_t letter = u'A';
    for (const elea::bridge::PlacedPerson &person : m_editor->settings().place_persons(persons, -1, 1))
        add(first + person.person, {{u"everyone"_s, false},
                                    {u"letter"_s, QString(QChar(letter++))},
                                    {u"across"_s, person.across},
                                    {u"cut"_s, QRectF(person.left, person.top, person.width, person.height)}});
    return people;
}

// What there is to choose from now, and what the photo has of it.
void Improvements::list()
{
    m_full = state() == State::Full ? MaskTool::Full::Subjects : MaskTool::Full::Nothing;
    m_people = placePeople();
    m_laid = Kind::Nothing;
    m_strength = 0;
    std::vector<Row> rows;
    if (m_open && part() != Part::Photo) {
        const elea::bridge::Editor &settings = m_editor->settings();
        const Improvable &subject = place().subject;
        const auto laid = settings.improvement(improved());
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
            if (subject && isKnown) {
                auto made = settings.improved(**subject, toBridge(kind), std::uint32_t(strength));
                row.isUsable = made.full == elea::bridge::MaskFull::Nothing;
                if (row.isUsable)
                    row.stage = std::make_shared<const rust::Box<elea::bridge::Stage>>(std::move(made.stage));
                else
                    m_full = MaskTool::toFull(made.full);
            }
            rows.push_back(std::move(row));
        };
        add(Kind::Nothing, 0, true);
        for (const Improvement improvement : elea::bridge::improvements_of(improved())) {
            const Kind kind = toKind(improvement);
            const int start = startOf(kind);
            if (kind == m_laid)
                add(kind, m_strength, true);
            else if (start > 0 || state() == State::Searching)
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
    if (part == Part::Sky)
        m_skySearch.retry();
    if (part == Part::Subject) {
        m_isAsked = true;
        m_personsSearch.retry();
        m_subjectSearch.retry();
    }
    if (m_open)
        follow();
    else
        emit changed();
}

void Improvements::choosePerson(int index)
{
    const QVariantMap person = m_people.value(index).toMap();
    if (!m_open || !person.value(u"free"_s).toBool())
        return;
    m_held = share(m_persons->persons->improvable(std::uint32_t(person.value(u"place"_s).toInt())));
    if (m_laid != Kind::Nothing && !(*m_held)->is_same(**m_somebody.subject))
        lay(m_held, m_laid, m_strength, false);
    else
        follow();
}

// With a strength of 0 the photo has none.
void Improvements::lay(const Improvable &subject, Kind kind, int strength, bool held)
{
    m_editor->change([&](elea::bridge::Editor &editor) {
        editor.improve(**subject, toBridge(kind), std::uint32_t(strength), held);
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
        lay(place().subject, before, 0, false);
    else
        lay(place().subject, kind, startOf(kind), false);
    emit rearranged();
    if (isAgain && before != Kind::Nothing)
        emit takenAway(before);
}

void Improvements::setStrength(qreal strength)
{
    if (m_open && m_laid != Kind::Nothing)
        // At 0 nothing would tell any more which one it is.
        lay(place().subject, m_laid, std::clamp(qRound(strength), 1, 100), true);
}
