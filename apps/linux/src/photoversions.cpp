#include "photoversions.h"

#include "editlooks.h"

#include <QJSEngine>
#include <QThreadPool>

#include <algorithm>
#include <chrono>
#include <utility>

using namespace Qt::StringLiterals;
using namespace std::chrono_literals;

namespace {

// Of a tile in pixels: enough for a screen of twice the density.
constexpr QSize kTile(160, 112);
// How long one is picked before it is drawn, so that none is for those the keys only went over.
constexpr auto kRest = 80ms;
// As many as the server keeps of a photo, and how long their names are at most.
constexpr qsizetype kMostVersions = 20;
constexpr qsizetype kLongestName = 80;

using elea::bridge::PhotoState;

std::shared_ptr<const PhotoVersions::State> held(PhotoVersions::State state)
{
    return std::make_shared<const PhotoVersions::State>(std::move(state));
}

// The middle of a picture, as large as a tile.
QImage tileOf(const QImage &picture)
{
    if (picture.isNull())
        return {};
    const QImage covering = picture.scaled(kTile, Qt::KeepAspectRatioByExpanding, Qt::SmoothTransformation);
    return covering.copy(QRect(QPoint((covering.width() - kTile.width()) / 2, (covering.height() - kTile.height()) / 2), kTile));
}

QString freeName(const QStringList &taken)
{
    for (int number = 1;; ++number) {
        const QString name = PhotoVersions::tr("Version %L1").arg(number);
        if (!taken.contains(name))
            return name;
    }
}

bool isTooLong(const QString &name)
{
    return name.trimmed().toUcs4().size() > kLongestName;
}

bool hasControls(const QString &name)
{
    return std::ranges::any_of(name.trimmed(), [](QChar letter) { return letter.category() == QChar::Other_Control; });
}

} // namespace

PhotoVersions::PhotoVersions(QObject *parent)
    : QAbstractListModel(parent)
{
    m_rest.setSingleShot(true);
    m_rest.setInterval(kRest);
    connect(&m_rest, &QTimer::timeout, this, &PhotoVersions::drawPicked);
}

PhotoVersions::~PhotoVersions()
{
    for (const auto &stopped : {m_pictureStopped, m_tilesStopped}) {
        if (stopped)
            *stopped = true;
    }
}

int PhotoVersions::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(m_rows.size());
}

QVariant PhotoVersions::data(const QModelIndex &index, int role) const
{
    if (!checkIndex(index, CheckIndexOption::IndexIsValid))
        return {};
    const Row &row = m_rows[size_t(index.row())];
    switch (role) {
    case NameRole:
        return titleOf(row);
    case NamedRole:
        return row.place == Place::Named;
    case PictureRole:
        return row.picture;
    case ShownRole:
        return row.isShown;
    case PickedRole:
        return index.row() == picked();
    case TickedRole:
        return isTicked(row);
    case CopiableRole:
        return isCopiable(row);
    default:
        return {};
    }
}

QHash<int, QByteArray> PhotoVersions::roleNames() const
{
    return {{NameRole, "name"}, {NamedRole, "named"}, {PictureRole, "picture"}, {ShownRole, "shown"},
            {PickedRole, "picked"}, {TickedRole, "ticked"}, {CopiableRole, "copiable"}};
}

PhotoLibrary *PhotoVersions::library() const
{
    return m_library;
}

void PhotoVersions::setLibrary(PhotoLibrary *library)
{
    if (m_library == library)
        return;
    if (m_library)
        m_library->disconnect(this);
    m_library = library;
    if (m_library) {
        connect(m_library, &PhotoLibrary::changed, this, &PhotoVersions::read);
        connect(m_library, &PhotoLibrary::accountChanged, this, &PhotoVersions::read);
        connect(m_library, &PhotoLibrary::refreshingChanged, this, &PhotoVersions::retry);
    }
    emit libraryChanged();
    read();
}

qint64 PhotoVersions::key() const
{
    return m_key;
}

void PhotoVersions::setKey(qint64 key)
{
    if (m_key == key)
        return;
    // Nothing of one photo is for another.
    setOpen(false);
    clearLook(Note::None);
    m_key = key;
    m_ticked.reset();
    beginResetModel();
    m_rows.clear();
    endResetModel();
    emit keyChanged();
    read();
}

bool PhotoVersions::isOpen() const
{
    return m_open;
}

void PhotoVersions::setOpen(bool open)
{
    if (m_open == open)
        return;
    m_open = open;
    m_place.reset();
    emit openChanged();
    follow();
    if (m_open)
        drawTiles();
    else if (m_tilesStopped)
        *m_tilesStopped = true;
}

bool PhotoVersions::isOffered() const
{
    // The original is always there.
    return m_rows.size() > 1;
}

bool PhotoVersions::isKept() const
{
    return std::ranges::any_of(m_rows, [](const Row &row) { return row.place == Place::Named; });
}

int PhotoVersions::ticked() const
{
    return int(std::ranges::count_if(m_rows, [this](const Row &row) { return isTicked(row); }));
}

QString PhotoVersions::shownName() const
{
    const auto shown = std::ranges::find_if(m_rows, [](const Row &row) { return row.isShown && row.place == Place::Named; });
    return shown == m_rows.end() ? QString() : shown->name;
}

int PhotoVersions::unnamed() const
{
    return !m_rows.empty() && m_rows.front().place == Place::Now ? 0 : -1;
}

int PhotoVersions::picked() const
{
    const auto isPicked = [&](const Row &row) { return m_place && row.place == m_place->first && row.name == m_place->second; };
    auto row = std::ranges::find_if(m_rows, isPicked);
    if (row == m_rows.end())
        row = std::ranges::find_if(m_rows, &Row::isShown);
    return row == m_rows.end() ? -1 : int(row - m_rows.begin());
}

bool PhotoVersions::isChoosable() const
{
    const int row = picked();
    return row >= 0 && !m_rows[size_t(row)].isShown && (*m_rows[size_t(row)].state)->is_known();
}

FullPicture *PhotoVersions::picture() const
{
    return m_picture.get();
}

PhotoVersions::Note PhotoVersions::note() const
{
    return m_note;
}

QStringList PhotoVersions::names() const
{
    QStringList names;
    for (const Row &row : m_rows) {
        if (row.place == Place::Named)
            names.append(row.name);
    }
    return names;
}

QString PhotoVersions::nameOf(const PhotoState &state) const
{
    return m_states ? toQString((*m_states)->name_of(state)) : QString();
}

void PhotoVersions::pick(int row)
{
    if (row < 0 || row >= rowCount() || row == picked())
        return;
    m_place = {m_rows[size_t(row)].place, m_rows[size_t(row)].name};
    follow();
}

void PhotoVersions::tick(int row)
{
    if (row < 0 || row >= rowCount() || !isCopiable(m_rows[size_t(row)]))
        return;
    std::vector<std::shared_ptr<const State>> ticked;
    for (int other = 0; other < rowCount(); ++other) {
        if (isTicked(m_rows[size_t(other)]) != (other == row))
            ticked.push_back(m_rows[size_t(other)].state);
    }
    m_ticked = std::move(ticked);
    emit dataChanged(index(row), index(row), {TickedRole});
    emit listed();
}

void PhotoVersions::tickShown()
{
    m_ticked.reset();
    if (!m_rows.empty())
        emit dataChanged(index(0), index(rowCount() - 1), {TickedRole});
    emit listed();
}

std::vector<std::shared_ptr<const PhotoVersions::State>> PhotoVersions::toCopy() const
{
    std::vector<std::shared_ptr<const State>> states;
    bool isOnlyShown = true;
    for (const Row &row : m_rows) {
        if (!isTicked(row))
            continue;
        states.push_back(row.state);
        isOnlyShown = isOnlyShown && row.isShown;
    }
    if (isOnlyShown)
        states.clear();
    return states;
}

QVariant PhotoVersions::choose()
{
    if (!m_library || !isChoosable())
        return {};
    return m_library->reportEdited(m_library->bridge().show_state(m_key, **m_rows[size_t(picked())].state));
}

void PhotoVersions::letGo()
{
    const int row = picked();
    if (m_picture && row >= 0 && m_rows[size_t(row)].isShown)
        clearLook(Note::None);
}

bool PhotoVersions::keep(const QString &name)
{
    const int row = unnamed();
    return row >= 0 && keep(name, **m_rows[size_t(row)].state);
}

bool PhotoVersions::keep(const QString &name, const PhotoState &state)
{
    return m_library && m_library->report(m_library->bridge().keep_version(m_key, toRust(name.toUtf8()), state));
}

bool PhotoVersions::rename(const QString &from, const QString &to)
{
    if (!m_library || !m_library->report(m_library->bridge().rename_version(m_key, toRust(from.toUtf8()), toRust(to.toUtf8()))))
        return false;
    // Stays with it.
    if (m_place && m_place->second == from)
        m_place->second = to.trimmed();
    return true;
}

QVariant PhotoVersions::drop(const QString &name)
{
    if (!m_library)
        return {};
    const elea::bridge::VersionDropped dropped = m_library->bridge().drop_version(m_key, toRust(name.toUtf8()));
    if (!m_library->report(dropped.outcome))
        return {};
    return toQString(dropped.undo);
}

QString PhotoVersions::suggestedName() const
{
    const int row = unnamed();
    return row < 0 ? QString() : suggestedName(**m_rows[size_t(row)].state, names());
}

QString PhotoVersions::suggestedName(const PhotoState &state, const QStringList &taken) const
{
    const elea::bridge::StyleName style = state.style();
    const QString look = style.is_any ? EditLooks::nameOf(style) : QString();
    return look.trimmed().isEmpty() || taken.contains(look) || isTooLong(look) || hasControls(look) ? freeName(taken) : look;
}

QVariantMap PhotoVersions::saving(PhotoEditor *editor) const
{
    if (!editor || !m_states)
        return {};
    const State after = editor->settings().state_to_save(**m_states);
    const State before = (*m_states)->shown();
    const QString own = nameOf(*after);
    const bool isEarlierUnnamed = !before->is_original() && !before->is_same(*after) && nameOf(*before).isEmpty();
    QStringList taken = names();
    // Two states are not to be offered the same number.
    if (isEarlierUnnamed)
        taken.append(freeName(taken));
    return {{u"own"_s, own},
            {u"suggested"_s, own.isEmpty() ? suggestedName(*after, taken) : own},
            {u"isEarlierUnnamed"_s, isEarlierUnnamed}};
}

QString PhotoVersions::earlierBeside(const QString &name) const
{
    QStringList taken = names();
    if (!taken.contains(name.trimmed()))
        taken.append(name.trimmed());
    return taken.size() < kMostVersions ? freeName(taken) : QString();
}

QString PhotoVersions::problemOf(const QString &name) const
{
    if (isTooLong(name))
        return tr("Use at most 80 characters.");
    if (hasControls(name))
        return PhotoLibrary::describe(PhotoLibrary::Problem::InvalidVersionName);
    const QStringList taken = names();
    if (taken.size() >= kMostVersions && !taken.contains(name.trimmed()))
        return PhotoLibrary::describe(PhotoLibrary::Problem::TooManyVersions);
    return {};
}

QString PhotoVersions::problemOf(const QString &name, const QString &inPlaceOf) const
{
    if (isTooLong(name))
        return tr("Use at most 80 characters.");
    if (hasControls(name))
        return PhotoLibrary::describe(PhotoLibrary::Problem::InvalidVersionName);
    if (name.trimmed() != inPlaceOf && names().contains(name.trimmed()))
        return PhotoLibrary::describe(PhotoLibrary::Problem::VersionExists);
    return {};
}

QString PhotoVersions::moved(const QString &name) const
{
    return names().contains(name.trimmed())
        ? tr("“%1” then stands for this. What has the name now stays in the history.").arg(name.trimmed())
        : QString();
}

QString PhotoVersions::titleOf(const Row &row) const
{
    switch (row.place) {
    case Place::Now:
        return tr("Shown now");
    case Place::Named:
        return row.name;
    case Place::Original:
        break;
    }
    return tr("Original");
}

bool PhotoVersions::isTicked(const Row &row) const
{
    if (!m_ticked)
        return row.isShown;
    return isCopiable(row) && std::ranges::any_of(*m_ticked, [&](const auto &state) { return (*state)->is_same(**row.state); });
}

bool PhotoVersions::isCopiable(const Row &row)
{
    return row.isShown || (*row.state)->is_known();
}

void PhotoVersions::read()
{
    if (m_library && m_key >= 0 && m_library->keepsVersions()) {
        try {
            setStates(m_library->bridge().photo_states(m_key));
            return;
        } catch (const rust::Error &) {
            // It is gone since a moment ago.
        }
    }
    m_states.reset();
    list({});
}

void PhotoVersions::setStates(rust::Box<elea::bridge::PhotoStates> states)
{
    m_states = std::move(states);
    const auto shown = held((*m_states)->shown());
    const auto kept = (*m_states)->versions();
    std::vector<Row> rows;
    const bool isOriginal = (*shown)->is_original();
    if (!isOriginal && std::ranges::none_of(kept, &elea::bridge::KeptVersion::is_shown))
        rows.push_back({Place::Now, {}, shown, true});
    for (std::uint32_t index = 0; index < kept.size(); ++index)
        rows.push_back({Place::Named, toQString(kept[index].name), held((*m_states)->version(index)), kept[index].is_shown});
    rows.push_back({Place::Original, {}, held(elea::bridge::original_state()), isOriginal});
    list(std::move(rows));
}

// Those that stay keep their pictures, and as long as none comes or goes also their place.
void PhotoVersions::list(std::vector<Row> rows)
{
    for (Row &row : rows) {
        const auto isSame = [&](const Row &one) { return (*one.state)->is_same(**row.state); };
        // Comparing takes its time, and mostly it is in its place.
        auto known = std::ranges::find_if(m_rows, [&](const Row &one) { return one.isAt(row) && isSame(one); });
        if (known == m_rows.end())
            known = std::ranges::find_if(m_rows, isSame);
        if (known != m_rows.end())
            row.picture = known->picture;
    }
    // After an edit it is the outcome that is looked at.
    const auto was = std::ranges::find_if(m_rows, &Row::isShown);
    const auto now = std::ranges::find_if(rows, &Row::isShown);
    if (was != m_rows.end() && now != rows.end() && !(*was->state)->is_same(**now->state))
        m_place.reset();
    if (std::ranges::equal(m_rows, rows, &Row::isAt)) {
        m_rows = std::move(rows);
        if (!m_rows.empty())
            emit dataChanged(index(0), index(rowCount() - 1));
    } else {
        beginResetModel();
        m_rows = std::move(rows);
        endResetModel();
    }
    // One that is gone is not picked again when it comes back.
    if (m_place && std::ranges::none_of(m_rows, [&](const Row &row) { return row.place == m_place->first && row.name == m_place->second; }))
        m_place.reset();
    // Of the original alone there is nothing to look through.
    if (m_open && !isOffered()) {
        setOpen(false);
        return;
    }
    follow();
    if (m_open)
        drawTiles();
}

void PhotoVersions::follow()
{
    if (!m_rows.empty())
        emit dataChanged(index(0), index(rowCount() - 1), {PickedRole});
    emit listed();
    look();
}

// Has what is picked in place of the photo, unless the photo shows it.
void PhotoVersions::look()
{
    const int row = picked();
    if (row < 0) {
        clearLook(Note::None);
        return;
    }
    const std::shared_ptr<const State> state = m_rows[size_t(row)].state;
    const bool isDrawn = m_picture && (*m_drawn)->is_same(**state);
    if (m_rows[size_t(row)].isShown) {
        // What was just chosen stays until the photo itself shows it.
        if (!isDrawn)
            clearLook(Note::None);
        return;
    }
    if (!m_open) {
        clearLook(Note::None);
        return;
    }
    if (!(*state)->is_known()) {
        clearLook(Note::Unknown);
        return;
    }
    // What failed waits for the server.
    if ((m_wanted && (*m_wanted)->is_same(**state)) || (m_failed && (*m_failed)->is_same(**state)))
        return;
    if (m_pictureStopped)
        *m_pictureStopped = true;
    m_rest.stop();
    m_wanted.reset();
    m_failed.reset();
    // The one before stays until this one is there.
    if (!isDrawn) {
        m_wanted = state;
        m_rest.start();
    }
    m_note = isDrawn ? Note::None : Note::Loading;
    emit looked();
}

void PhotoVersions::clearLook(Note note)
{
    if (m_pictureStopped)
        *m_pictureStopped = true;
    m_rest.stop();
    m_wanted.reset();
    m_failed.reset();
    m_drawn.reset();
    const bool isOther = m_picture || m_note != note;
    // Until nobody shows it any more.
    const std::unique_ptr<FullPicture> before = std::move(m_picture);
    m_note = note;
    if (isOther)
        emit looked();
}

void PhotoVersions::drawPicked()
{
    if (!m_library || !m_wanted)
        return;
    m_pictureStopped = std::make_shared<std::atomic_bool>(false);
    PhotoLibrary *library = m_library;
    const elea::bridge::Library *bridge = &library->bridge();
    library->pictureWorker().start([bridge, library, self = QPointer<PhotoVersions>(this), key = m_key, state = m_wanted,
                                    stopped = m_pictureStopped] {
        if (*stopped)
            return;
        QImage picture;
        try {
            picture = toQImage(bridge->picture_in(key, **state, elea::bridge::ImageSize::Full));
        } catch (const rust::Error &) {
            // Its note says so.
        }
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, stopped, picture] {
                if (self && !*stopped)
                    self->setPicture(picture);
            },
            Qt::QueuedConnection);
    });
}

void PhotoVersions::setPicture(const QImage &image)
{
    if (!m_wanted)
        return;
    if (image.isNull()) {
        const auto failed = m_wanted;
        clearLook(Note::Failed);
        m_failed = failed;
        return;
    }
    const std::unique_ptr<FullPicture> before = std::move(m_picture);
    m_picture = std::make_unique<FullPicture>();
    QJSEngine::setObjectOwnership(m_picture.get(), QJSEngine::CppOwnership);
    m_picture->setScalable(true);
    m_picture->setImage(image);
    m_drawn = std::exchange(m_wanted, nullptr);
    m_note = Note::None;
    emit looked();
}

// The server may be back.
void PhotoVersions::retry()
{
    if (!m_library->refreshing() && m_library->problem() == PhotoLibrary::Problem::None && m_open) {
        m_failed.reset();
        look();
        drawTiles();
    }
}

// Draws the tiles that have no picture yet.
void PhotoVersions::drawTiles()
{
    if (m_tilesStopped)
        *m_tilesStopped = true;
    std::vector<std::shared_ptr<const State>> missing;
    for (const Row &row : m_rows) {
        if (row.picture.isNull() && (*row.state)->is_known())
            missing.push_back(row.state);
    }
    if (!m_library || missing.empty())
        return;
    m_tilesStopped = std::make_shared<std::atomic_bool>(false);
    PhotoLibrary *library = m_library;
    const elea::bridge::Library *bridge = &library->bridge();
    library->workers().start([bridge, library, self = QPointer<PhotoVersions>(this), key = m_key, missing,
                              stopped = m_tilesStopped] {
        for (const auto &state : missing) {
            if (*stopped)
                return;
            QImage picture;
            try {
                picture = tileOf(toQImage(bridge->picture_in(key, **state, elea::bridge::ImageSize::Regular)));
            } catch (const rust::Error &) {
                // It can still be picked without one.
                continue;
            }
            QMetaObject::invokeMethod(
                library, [self, stopped, state, picture] {
                    if (!self || *stopped)
                        return;
                    const auto row = std::ranges::find_if(
                        self->m_rows, [&](const Row &one) { return (*one.state)->is_same(**state); });
                    if (row == self->m_rows.end())
                        return;
                    row->picture = picture;
                    const QModelIndex changed = self->index(int(row - self->m_rows.begin()));
                    emit self->dataChanged(changed, changed, {PictureRole});
                },
                Qt::QueuedConnection);
        }
    });
}
