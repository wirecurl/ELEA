#include "slideshow.h"

#include <algorithm>

using namespace Qt::StringLiterals;

namespace {

// So many pictures are loaded before their turn.
constexpr int kAhead = 2;

// After so many pictures the server did not give, something else must be wrong, such as the connection.
constexpr int kMostFailures = 3;

} // namespace

Slideshow::Slideshow(QObject *parent)
    : QAbstractListModel(parent)
{
    m_timer.setSingleShot(true);
    m_timer.setTimerType(Qt::PreciseTimer);
    connect(&m_timer, &QTimer::timeout, this, [this] {
        m_spent = qint64(m_seconds) * 1000;
        goOnWhenDone();
    });
}

Assets *Slideshow::assets() const
{
    return m_assets;
}

qint64 Slideshow::shown() const
{
    return m_shown;
}

int Slideshow::shownIndex() const
{
    return m_assets ? m_assets->indexOfKey(m_shown) : -1;
}

qint64 Slideshow::under() const
{
    return m_under;
}

qint64 Slideshow::upcoming() const
{
    return empty() || m_under >= 0 ? -1 : photoAt(following(m_goal.place));
}

int Slideshow::turn() const
{
    return m_turn;
}

bool Slideshow::empty() const
{
    return size() == 0;
}

bool Slideshow::waiting() const
{
    return !empty() && !m_stuck && m_shown != m_goal.photo;
}

bool Slideshow::stuck() const
{
    return m_stuck;
}

bool Slideshow::canGoBack() const
{
    return !m_stuck && !empty() && m_goal.place > 0;
}

bool Slideshow::canGoOn() const
{
    return !m_stuck && size() > 1;
}

bool Slideshow::offline() const
{
    return m_offline;
}

int Slideshow::seconds() const
{
    return m_seconds;
}

void Slideshow::setSeconds(int seconds)
{
    if (seconds == m_seconds)
        return;
    stopClock();
    m_seconds = seconds;
    emit secondsChanged();
    updateClock();
}

bool Slideshow::running() const
{
    return m_running;
}

void Slideshow::setRunning(bool running)
{
    if (running == m_running)
        return;
    m_running = running;
    emit runningChanged();
    updateClock();
}

bool Slideshow::moving() const
{
    return m_moving;
}

void Slideshow::setMoving(bool moving)
{
    if (moving == m_moving)
        return;
    m_moving = moving;
    emit movingChanged();
    goOnWhenDone();
}

void Slideshow::start(Assets *assets, int from, const QList<qint64> &only, bool offline)
{
    m_assets = assets;
    m_picked = QSet<qint64>(only.begin(), only.end());
    m_offline = offline;
    choose();
    if (!empty()) {
        const int place = m_picked.isEmpty() ? std::clamp(from, 0, size() - 1) : 0;
        m_start = {photoAt(place), place};
    }
    if (assets)
        connect(assets, &Assets::reset, this, &Slideshow::follow);
    go(m_start.place);
}

void Slideshow::next()
{
    if (empty() || m_stuck)
        return;
    m_forwards = true;
    go(following(m_goal.place));
}

void Slideshow::previous()
{
    if (!canGoBack())
        return;
    m_forwards = false;
    go(m_goal.place - 1);
}

void Slideshow::retry()
{
    m_stuck = false;
    m_offline = false;
    m_failures = 0;
    for (qsizetype row = m_slides.size() - 1; row >= 0; --row) {
        if (m_slides[row].picture == Picture::There)
            continue;
        beginRemoveRows({}, int(row), int(row));
        m_slides.removeAt(row);
        endRemoveRows();
    }
    m_forwards = true;
    go(m_goal.place);
}

void Slideshow::arrived(qint64 photo, bool there)
{
    // Later, since it may come from a slide that is only being made.
    QMetaObject::invokeMethod(this, [this, photo, there] { take(photo, there); }, Qt::QueuedConnection);
}

void Slideshow::take(qint64 photo, bool there)
{
    Slide *of = slide(photo);
    if (!of)
        return;
    // One that shows and changed meanwhile stays, with what is kept of it if need be.
    if (of->picture == Picture::There) {
        if (!there && !of->kept)
            showKept(*of);
        return;
    }
    if (there) {
        of->picture = Picture::There;
        if (!of->kept)
            m_failures = 0;
    } else if (of->kept) {
        of->picture = Picture::Missing;
    } else {
        m_offline = m_offline || ++m_failures >= kMostFailures;
        showKept(*of);
    }
    settle();
}

// One that is kept is better than none.
void Slideshow::showKept(Slide &slide)
{
    slide.kept = true;
    const QModelIndex row = index(int(&slide - m_slides.constData()), 0);
    emit dataChanged(row, row, {SourceRole});
}

void Slideshow::covered(qint64 photo)
{
    // It may be told only once the next one comes in over it.
    if (photo != m_shown)
        return;
    m_under = -1;
    updateSlides();
    emit changed();
}

void Slideshow::reached()
{
    m_failures = 0;
    if (m_stuck) {
        retry();
    } else if (m_offline) {
        m_offline = false;
        emit changed();
    }
}

int Slideshow::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(m_slides.size());
}

QVariant Slideshow::data(const QModelIndex &index, int role) const
{
    if (!checkIndex(index, CheckIndexOption::IndexIsValid | CheckIndexOption::ParentIsInvalid))
        return {};
    const Slide &slide = m_slides[index.row()];
    switch (role) {
    case PhotoRole:
        return slide.photo;
    case SourceRole:
        return PhotoLibrary::imageAddress(slide.photo, slide.kept ? u"kept"_s : u"full"_s, slide.version);
    case VideoRole:
        return slide.video;
    case LiveRole:
        return slide.live;
    default:
        return {};
    }
}

QHash<int, QByteArray> Slideshow::roleNames() const
{
    return {{PhotoRole, "photo"}, {SourceRole, "source"}, {VideoRole, "video"}, {LiveRole, "live"}};
}

// The view was read again, and something may have come or gone.
void Slideshow::follow()
{
    choose();
    if (empty())
        m_shown = m_under = -1;
    else
        m_goal.place = placeOf(m_goal);
    // One that is only gone from the view stays until the next is there.
    if (!has(m_shown))
        m_shown = -1;
    if (!has(m_under))
        m_under = -1;
    for (qsizetype row = 0; row < m_slides.size(); ++row) {
        Slide &slide = m_slides[row];
        // One that is gone keeps its picture while it shows.
        const int at = m_assets ? m_assets->indexOfKey(slide.photo) : -1;
        if (at < 0 || m_assets->version(at) == slide.version)
            continue;
        slide.version = m_assets->version(at);
        // The new picture of one that shows is rather the server's than kept here, whatever came of it before.
        if (slide.picture == Picture::There)
            slide.kept = false;
        else if (slide.picture == Picture::Missing)
            slide.picture = Picture::Loading;
        emit dataChanged(index(int(row), 0), index(int(row), 0), {SourceRole});
    }
    settle();
}

void Slideshow::choose()
{
    m_chosen.clear();
    if (!m_assets || m_picked.isEmpty())
        return;
    QList<int> indexes;
    for (const qint64 photo : std::as_const(m_picked)) {
        if (const int index = m_assets->indexOfKey(photo); index >= 0)
            indexes.append(index);
    }
    std::ranges::sort(indexes);
    for (const int index : std::as_const(indexes))
        m_chosen.append(m_assets->assetKey(index));
}

bool Slideshow::has(qint64 photo) const
{
    const PhotoLibrary *library = m_assets ? m_assets->library() : nullptr;
    if (!library || m_assets->indexOfKey(photo) >= 0)
        return true;
    try {
        return library->bridge().version(photo) != 0;
    } catch (const rust::Error &) {
        return false;
    }
}

int Slideshow::size() const
{
    if (!m_assets)
        return 0;
    return m_picked.isEmpty() ? m_assets->count() : int(m_chosen.size());
}

qint64 Slideshow::photoAt(int place) const
{
    return m_picked.isEmpty() ? m_assets->assetKey(place) : m_chosen[place];
}

int Slideshow::placeOf(const Position &position) const
{
    const int place = m_picked.isEmpty() ? m_assets->indexOfKey(position.photo) : int(m_chosen.indexOf(position.photo));
    return place >= 0 ? place : std::min(position.place, size() - 1);
}

int Slideshow::following(int place) const
{
    return place < size() - 1 ? place + 1 : placeOf(m_start);
}

Slideshow::Slide *Slideshow::slide(qint64 photo)
{
    const auto found = std::ranges::find(m_slides, photo, &Slide::photo);
    return found == m_slides.end() ? nullptr : &*found;
}

void Slideshow::go(int place)
{
    m_goal.place = place;
    m_sent = true;
    m_passed = 0;
    m_passedFrom = place;
    settle();
}

// Shows the slide it is at if its picture is there, or else goes on past those without one.
void Slideshow::settle()
{
    while (!empty() && !m_stuck) {
        m_goal.photo = photoAt(m_goal.place);
        if (m_goal.photo == m_shown) {
            if (m_sent)
                newTurn();
            break;
        }
        const Slide *goal = slide(m_goal.photo);
        if (!goal || goal->picture == Picture::Loading)
            break;
        if (goal->picture == Picture::There) {
            show(m_goal.photo);
            break;
        }
        if (!passOver())
            break;
    }
    updateSlides();
    emit changed();
}

// Goes on the way the slide was reached; false when nothing is left to go to.
bool Slideshow::passOver()
{
    m_sent = true;
    if (!m_forwards && m_goal.place == 0) {
        // Before the first there is nothing.
        m_forwards = true;
        m_passed = 0;
        m_passedFrom = 0;
    }
    ++m_passed;
    if (m_forwards && m_passed >= size() - std::min(m_passedFrom, placeOf(m_start))) {
        const int place = shownIndex() >= 0 ? placeOf({m_shown, -1}) : -1;
        if (place < 0) {
            m_stuck = true;
            return false;
        }
        m_goal.place = place;
        return true;
    }
    m_goal.place = m_forwards ? following(m_goal.place) : m_goal.place - 1;
    return true;
}

void Slideshow::show(qint64 photo)
{
    m_under = m_shown;
    m_shown = photo;
    newTurn();
}

void Slideshow::newTurn()
{
    m_sent = false;
    m_passed = 0;
    m_timer.stop();
    m_spent = 0;
    ++m_turn;
    emit turned();
    updateClock();
}

// Whole libraries do not fit into memory, so only these few pictures are held.
void Slideshow::updateSlides()
{
    QList<qint64> wanted;
    const auto want = [&wanted](qint64 photo) {
        if (photo >= 0 && !wanted.contains(photo))
            wanted.append(photo);
    };
    want(m_shown);
    want(m_under);
    if (!empty() && !m_stuck) {
        int place = m_goal.place;
        want(m_goal.photo);
        for (int ahead = 0; ahead < kAhead; ++ahead) {
            place = following(place);
            // While one slide fades into the next, a new picture on its way to the graphics card would hold up a frame.
            if (const qint64 photo = photoAt(place); m_under < 0 || slide(photo))
                want(photo);
        }
    }
    for (qsizetype row = m_slides.size() - 1; row >= 0; --row) {
        if (wanted.contains(m_slides[row].photo))
            continue;
        beginRemoveRows({}, int(row), int(row));
        m_slides.removeAt(row);
        endRemoveRows();
    }
    for (const qint64 photo : std::as_const(wanted)) {
        if (slide(photo))
            continue;
        const int row = int(m_slides.size());
        beginInsertRows({}, row, row);
        const int at = m_assets->indexOfKey(photo);
        m_slides.append({photo, m_offline, m_assets->isVideo(at), m_assets->isLivePhoto(at), m_assets->version(at)});
        endInsertRows();
    }
}

void Slideshow::stopClock()
{
    if (!m_timer.isActive())
        return;
    m_timer.stop();
    m_spent += m_since.elapsed();
}

void Slideshow::updateClock()
{
    stopClock();
    if (!m_running || m_shown < 0)
        return;
    const qint64 left = qint64(m_seconds) * 1000 - m_spent;
    if (left <= 0) {
        goOnWhenDone();
        return;
    }
    m_since.start();
    m_timer.start(int(left));
}

void Slideshow::goOnWhenDone()
{
    if (m_running && !m_moving && m_shown >= 0 && m_spent >= qint64(m_seconds) * 1000)
        next();
}
