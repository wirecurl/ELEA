#include "editlooks.h"

#include <QCollator>
#include <QGuiApplication>
#include <QLocale>
#include <QThreadPool>

#include <algorithm>
#include <chrono>
#include <utility>

using namespace std::chrono_literals;
using namespace Qt::StringLiterals;

namespace {

using elea::bridge::PresetNoteKind;
using elea::bridge::StyleOffer;

const QString kNone = u"none"_s;
// As the library names it.
const QString kCorrection = u"auto"_s;
const QString kBuiltIn = u"builtIn"_s;
const QString kUngrouped = u"ungrouped"_s;
const QString kGroup = u"group:"_s;
// Of a tile in pixels: enough for a screen of twice the density.
constexpr std::uint32_t kSide = 192;
// How long the settings may not change until the looks are fitted to them.
constexpr auto kRest = 150ms;

QString titleOf(const QString &preset, const QString &look, bool correction)
{
    if (!preset.isEmpty())
        return preset;
    if (correction)
        return EditLooks::tr("Auto", "look");
    return look.isEmpty() ? EditLooks::tr("Preset") : EditLooks::lookName(look);
}

bool isPreset(const StyleOffer &offer)
{
    return !offer.name.empty();
}

QString collectionOf(const StyleOffer &offer)
{
    if (!isPreset(offer))
        return kBuiltIn;
    return offer.group.empty() ? kUngrouped : kGroup + toQString(offer.group);
}

QCollator alphabetical()
{
    QCollator collator;
    collator.setCaseSensitivity(Qt::CaseInsensitive);
    collator.setNumericMode(true);
    return collator;
}

QString describe(const elea::bridge::PresetNote &note)
{
    const QString detail = toQString(note.detail);
    switch (note.kind) {
    case PresetNoteKind::Profile:
        return detail.isEmpty() ? EditLooks::tr("a camera or colour profile") : EditLooks::tr("profile “%1”").arg(detail);
    case PresetNoteKind::LookTable:
        return EditLooks::tr("a look with a table of its own");
    case PresetNoteKind::OldProcess:
        return EditLooks::tr("settings of an old version of Lightroom");
    case PresetNoteKind::WhiteBalance:
        return EditLooks::tr("a fixed white balance");
    case PresetNoteKind::Automatic:
        return EditLooks::tr("automatic tone or white balance");
    case PresetNoteKind::Masks:
        return EditLooks::tr("masks");
    case PresetNoteKind::PointColor:
        return EditLooks::tr("single colours (Point Color)");
    case PresetNoteKind::Calibration:
        return EditLooks::tr("camera calibration");
    case PresetNoteKind::Texture:
        return EditLooks::tr("texture");
    case PresetNoteKind::Clarity:
        return EditLooks::tr("clarity");
    case PresetNoteKind::Dehaze:
        return EditLooks::tr("dehaze");
    case PresetNoteKind::Sharpening:
        return EditLooks::tr("sharpening");
    case PresetNoteKind::NoiseReduction:
        return EditLooks::tr("noise reduction");
    case PresetNoteKind::Grain:
        return EditLooks::tr("grain");
    case PresetNoteKind::Vignette:
        return EditLooks::tr("vignette");
    case PresetNoteKind::LensCorrection:
        return EditLooks::tr("lens corrections");
    case PresetNoteKind::LensBlur:
        return EditLooks::tr("lens blur");
    case PresetNoteKind::Transform:
        return EditLooks::tr("perspective");
    case PresetNoteKind::Crop:
        return EditLooks::tr("crop or angle");
    case PresetNoteKind::Hdr:
        return EditLooks::tr("HDR");
    case PresetNoteKind::ParametricCurve:
        return EditLooks::tr("the parametric curve");
    case PresetNoteKind::Other:
        break;
    }
    return EditLooks::tr("other settings (%1)").arg(detail.isEmpty() ? u"…"_s : detail);
}

} // namespace

QString EditLooks::nameOf(const elea::bridge::StyleName &style)
{
    return titleOf(toQString(style.name), toQString(style.look), style.is_correction);
}

QString EditLooks::lookName(const QString &key)
{
    if (key == "clear"_L1)
        return tr("Clear", "look");
    if (key == "portrait"_L1)
        return tr("Portrait", "look");
    if (key == "golden"_L1)
        return tr("Golden light", "look");
    if (key == "soft"_L1)
        return tr("Soft", "look");
    if (key == "faded"_L1)
        return tr("Faded", "look");
    if (key == "deep"_L1)
        return tr("Deep", "look");
    if (key == "dusk"_L1)
        return tr("Dusk", "look");
    if (key == "nordic"_L1)
        return tr("Nordic", "look");
    if (key == "meadow"_L1)
        return tr("Meadow", "look");
    if (key == "slate"_L1)
        return tr("Slate", "look");
    if (key == "ember"_L1)
        return tr("Ember", "look");
    if (key == "silver"_L1)
        return tr("Silver", "look");
    if (key == "charcoal"_L1)
        return tr("Charcoal", "look");
    if (key == "mist"_L1)
        return tr("Mist", "look");
    if (key == "umber"_L1)
        return tr("Umber", "look");
    return key;
}

EditLooks::Problem EditLooks::toReason(elea::bridge::FittingProblem problem)
{
    switch (problem) {
    case elea::bridge::FittingProblem::None:
        return Problem::None;
    case elea::bridge::FittingProblem::Offline:
        return Problem::Offline;
    case elea::bridge::FittingProblem::NotReady:
        return Problem::NotReady;
    case elea::bridge::FittingProblem::Failed:
        break;
    }
    return Problem::Failed;
}

EditLooks::EditLooks(QObject *parent)
    : QAbstractListModel(parent)
    , m_collection(kBuiltIn)
{
    m_rest.setSingleShot(true);
    m_rest.setInterval(kRest);
    connect(&m_rest, &QTimer::timeout, this, &EditLooks::fit);
    list();
}

EditLooks::~EditLooks()
{
    if (m_stopped)
        *m_stopped = true;
}

int EditLooks::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(m_rows.size());
}

QHash<int, QByteArray> EditLooks::roleNames() const
{
    return {{NameRole, "name"}, {PictureRole, "picture"}, {ChosenRole, "chosen"}, {AwaitedRole, "awaited"}, {UsableRole, "usable"}};
}

QVariant EditLooks::data(const QModelIndex &index, int role) const
{
    if (!checkIndex(index, CheckIndexOption::IndexIsValid))
        return {};
    const QString &id = m_rows[index.row()];
    switch (role) {
    case NameRole: {
        if (id == kNone)
            return tr("None", "look");
        const auto offer = std::ranges::find_if(m_offers, [&](const StyleOffer &offer) { return toQString(offer.id) == id; });
        return offer == m_offers.end() ? QString() : titleOf(toQString(offer->name), toQString(offer->look), id == kCorrection);
    }
    case PictureRole:
        return m_tiles.value(id).picture;
    case ChosenRole:
        return id == (m_awaited.isEmpty() ? chosenId() : m_awaited);
    case AwaitedRole:
        return id == m_awaited;
    case UsableRole: {
        const auto fitting = m_tiles.value(id).fitting;
        return id == kNone || !fitting || (*fitting)->has_style();
    }
    default:
        return {};
    }
}

PhotoEditor *EditLooks::editor() const
{
    return m_editor;
}

void EditLooks::setEditor(PhotoEditor *editor)
{
    if (m_editor == editor)
        return;
    if (m_editor)
        m_editor->disconnect(this);
    m_editor = editor;
    if (m_editor) {
        connect(m_editor, &PhotoEditor::opened, this, &EditLooks::reopen);
        connect(m_editor, &PhotoEditor::changed, this, [this] {
            readStyle();
            if (m_active && !isCurrent())
                m_rest.start();
        });
    }
    emit editorChanged();
    reopen();
}

bool EditLooks::isForMany() const
{
    return m_forMany;
}

void EditLooks::setForMany(bool forMany)
{
    if (m_forMany == forMany)
        return;
    m_forMany = forMany;
    emit forManyChanged();
    reopen();
}

bool EditLooks::isActive() const
{
    return m_active;
}

void EditLooks::setActive(bool active)
{
    if (m_active == active)
        return;
    m_active = active;
    emit activeChanged();
    if (!m_active)
        return;
    if (m_library)
        m_library->bridge().refresh_presets();
    fit();
}

PhotoLibrary *EditLooks::library() const
{
    return m_editor ? m_editor->library() : nullptr;
}

// Another photo, or none.
void EditLooks::reopen()
{
    if (m_library != library()) {
        if (m_library)
            m_library->disconnect(this);
        m_library = library();
        if (m_library) {
            connect(m_library, &PhotoLibrary::presetsChanged, this, &EditLooks::readOffers);
            connect(m_library, &PhotoLibrary::refreshingChanged, this, &EditLooks::retry);
            connect(m_library, &PhotoLibrary::problemChanged, this, &EditLooks::retry);
        }
    }
    if (m_stopped)
        *m_stopped = true;
    m_rest.stop();
    m_opened.reset();
    m_picked = false;
    m_awaited.clear();
    m_ground.reset();
    m_sitting.reset();
    m_room.reset();
    m_tiles.clear();
    readOffers();
    tellAll({PictureRole, ChosenRole, AwaitedRole, UsableRole});
    emit fitted();
    if (m_active)
        fit();
}

void EditLooks::readOffers()
{
    m_offers = {};
    m_laterPresets = 0;
    if (m_library) {
        try {
            m_offers = m_library->bridge().style_offers();
            m_laterPresets = int(m_library->bridge().later_presets());
        } catch (const rust::Error &) {
            // The store is unreadable; there is nothing to offer until the next change.
        }
    }
    readStyle();
    list();
    emit offersChanged();
    if (m_active)
        fit();
}

void EditLooks::readStyle()
{
    m_style = m_library && (m_picked || !m_forMany) ? m_library->bridge().laid_style(m_editor->settings())
                                                    : elea::bridge::LaidStyle{};
    m_hasMoreThanExposure = m_editor && m_editor->settings().has_more_than_exposure();
    m_savable = m_editor && (!m_editor->settings().light()->is_neutral() || !m_editor->isColourKnown());
    emit styleChanged();
    // Whether it can be fitted depends on which one it is.
    emit fitted();
    list();
    tellAll({ChosenRole});
}

// Lists the collection that is open.
void EditLooks::list()
{
    const auto offers = std::views::all(m_offers);
    const auto has = [&](const QString &collection) {
        return std::ranges::any_of(offers, [&](const StyleOffer &offer) { return collectionOf(offer) == collection; });
    };
    QString collection = kBuiltIn;
    if (m_opened) {
        collection = *m_opened;
    } else {
        const QString laid = toQString(m_style.offer);
        for (const StyleOffer &offer : m_offers) {
            if (!laid.isEmpty() && toQString(offer.id) == laid)
                collection = collectionOf(offer);
        }
    }
    if (!has(collection))
        collection = kBuiltIn;

    std::vector<std::pair<QString, QString>> presets;
    QStringList rows;
    if (!m_forMany)
        rows.append(kNone);
    for (const StyleOffer &offer : m_offers) {
        const QString id = toQString(offer.id);
        if (id == kCorrection)
            rows.append(id);
        else if (collectionOf(offer) != collection)
            continue;
        else if (isPreset(offer))
            presets.emplace_back(toQString(offer.name), id);
        else
            rows.append(id);
    }
    const QCollator collator = alphabetical();
    std::ranges::stable_sort(presets, [&](const auto &one, const auto &other) {
        return collator.compare(one.first, other.first) < 0;
    });
    for (const auto &[name, id] : presets)
        rows.append(id);

    if (rows != m_rows) {
        beginResetModel();
        m_rows = rows;
        endResetModel();
    }
    if (m_collection != collection) {
        m_collection = collection;
        emit collectionChanged();
    }
    const int row = int(m_rows.indexOf(chosenId()));
    if (m_row != row) {
        m_row = row;
        emit rowChanged();
    }
}

// Fits what is listed and not fitted yet to the photo as it is now.
void EditLooks::fit()
{
    const auto room = m_editor ? m_editor->darkroom()->room() : nullptr;
    if (!m_active || !m_library || !room)
        return;
    if (!isCurrent()) {
        m_room = room;
        m_ground = std::make_shared<const Ground>(m_editor->settings().ground());
        m_sitting.reset();
        for (Tile &tile : m_tiles)
            tile.fitting.reset();
        emit fitted();
    }
    if (m_stopped)
        *m_stopped = true;
    QStringList missing;
    for (const QString &id : std::as_const(m_rows)) {
        if (!m_tiles.value(id).fitting)
            missing.append(id);
    }
    if (missing.isEmpty())
        return;
    // First of all what someone waits for.
    if (const qsizetype awaited = missing.indexOf(m_awaited); awaited > 0)
        missing.move(awaited, 0);
    m_stopped = std::make_shared<std::atomic_bool>(false);
    PhotoLibrary *library = m_library;
    const elea::bridge::Library *bridge = &library->bridge();
    library->workers().start([bridge, library, self = QPointer<EditLooks>(this), key = m_editor->key(), missing, room,
                              ground = m_ground, known = m_sitting, forMany = m_forMany, stopped = m_stopped] {
        const auto sitting = known ? known : std::make_shared<const Sitting>(bridge->sitting(key, **ground, **room, kSide));
        for (const QString &id : missing) {
            if (*stopped)
                return;
            const QByteArray name = id.toUtf8();
            Tile tile;
            tile.fitting = std::make_shared<const Fitting>(forMany ? bridge->example(**sitting, toRust(name))
                                                                   : bridge->fitting(**sitting, toRust(name)));
            try {
                tile.picture = toQImage(bridge->tile(**room, **sitting, **tile.fitting));
            } catch (const rust::Error &) {
                // It can still be chosen without a picture.
            }
            // The library outlives its workers; this object may not.
            QMetaObject::invokeMethod(
                library, [self, stopped, sitting, id, tile] {
                    if (self && !*stopped)
                        self->arrive(id, sitting, tile);
                },
                Qt::QueuedConnection);
        }
    });
}

void EditLooks::arrive(const QString &id, const std::shared_ptr<const Sitting> &sitting, Tile tile)
{
    m_sitting = sitting;
    if (tile.picture.isNull())
        tile.picture = m_tiles.value(id).picture;
    m_tiles.insert(id, std::move(tile));
    if (const qsizetype row = m_rows.indexOf(id); row >= 0)
        emit dataChanged(index(int(row)), index(int(row)), {PictureRole, UsableRole});
    emit fitted();
    if (id != m_awaited)
        return;
    // Otherwise it is fitted once more, or it turned out to be nothing.
    if (lay(id, 100) || isCurrent())
        await({});
}

// Tries again what failed for want of the server.
void EditLooks::retry()
{
    if (!m_library || m_library->refreshing() || m_library->problem() != PhotoLibrary::Problem::None
        || problem() == Problem::None)
        return;
    m_sitting.reset();
    for (Tile &tile : m_tiles)
        tile.fitting.reset();
    if (m_active)
        fit();
}

// Whether the tiles are of the photo as it is.
bool EditLooks::isCurrent() const
{
    return m_ground && m_editor && m_room == m_editor->darkroom()->room()
        && (*m_ground)->is_same(*m_editor->settings().ground());
}

// Whether the style could be laid on.
bool EditLooks::lay(const QString &id, qreal strength)
{
    const auto fitting = m_tiles.value(id).fitting;
    if (!fitting || !(*fitting)->has_style() || !isCurrent())
        return false;
    m_picked = true;
    m_editor->change([&](elea::bridge::Editor &editor) { editor.lay(**fitting, strength); });
    return true;
}

void EditLooks::await(const QString &id)
{
    if (m_awaited == id)
        return;
    m_awaited = id;
    tellAll({ChosenRole, AwaitedRole});
}

QString EditLooks::chosenId() const
{
    return m_style.name.is_any ? toQString(m_style.offer) : kNone;
}

void EditLooks::tellAll(const QList<int> &roles)
{
    if (!m_rows.isEmpty())
        emit dataChanged(index(0), index(int(m_rows.size()) - 1), roles);
}

void EditLooks::choose(int row)
{
    if (!m_editor || row < 0 || row >= m_rows.size())
        return;
    const QString id = m_rows[row];
    if (id == kNone) {
        await({});
        m_editor->change([](elea::bridge::Editor &editor) { editor.remove_style(); });
        return;
    }
    if (lay(id, 100)) {
        await({});
        return;
    }
    const auto fitting = m_tiles.value(id).fitting;
    if (fitting && isCurrent())
        return;
    await(id);
    fit();
}

void EditLooks::setExact(bool exact)
{
    if (!m_editor || !isStyled() || exact == isExact())
        return;
    if (exact)
        m_editor->change([](elea::bridge::Editor &editor) { editor.lay_exactly(); });
    else if (canChangeExact())
        lay(chosenId(), m_editor->settings().amount(elea::bridge::LightSetting::Strength, 0));
}

void EditLooks::save(const QString &name, const QString &group, bool whole)
{
    if (!m_library || m_saving)
        return;
    m_saving = true;
    emit savingChanged();
    PhotoLibrary *library = m_library;
    const elea::bridge::Library *bridge = &library->bridge();
    const auto colour = std::make_shared<const rust::Box<elea::bridge::Colour>>(m_editor->settings().colour());
    library->workers().start([bridge, library, self = QPointer<EditLooks>(this), colour, name, group, whole] {
        const QByteArray nameUtf8 = name.toUtf8();
        const QByteArray groupUtf8 = group.toUtf8();
        const auto outcome = bridge->create_preset(**colour, toRust(nameUtf8), toRust(groupUtf8), whole);
        QMetaObject::invokeMethod(
            library, [self, name, problem = toProblem(outcome.error)] {
                if (!self)
                    return;
                self->m_saving = false;
                emit self->savingChanged();
                if (problem == PhotoLibrary::Problem::None)
                    emit self->saved(name.trimmed());
                else
                    emit self->notSaved(problem);
            },
            Qt::QueuedConnection);
    });
}

QVariantList EditLooks::collections() const
{
    QVariantList collections{QVariantMap{{u"value"_s, kBuiltIn}, {u"label"_s, tr("Built-in looks")}}};
    for (const QString &group : groups())
        collections.append(QVariantMap{{u"value"_s, kGroup + group}, {u"label"_s, group}});
    if (std::ranges::any_of(m_offers, [](const StyleOffer &offer) { return collectionOf(offer) == kUngrouped; }))
        collections.append(QVariantMap{{u"value"_s, kUngrouped}, {u"label"_s, tr("Presets without a group")}});
    return collections;
}

QString EditLooks::collection() const
{
    return m_collection;
}

void EditLooks::setCollection(const QString &collection)
{
    if (m_opened == collection)
        return;
    m_opened = collection;
    list();
    if (m_active)
        fit();
}

QStringList EditLooks::groups() const
{
    QStringList groups;
    for (const StyleOffer &offer : m_offers) {
        if (!offer.group.empty())
            groups.append(toQString(offer.group));
    }
    groups.removeDuplicates();
    const QCollator collator = alphabetical();
    std::ranges::sort(groups, [&](const QString &one, const QString &other) { return collator.compare(one, other) < 0; });
    return groups;
}

bool EditLooks::hasPresets() const
{
    return m_laterPresets > 0 || std::ranges::any_of(m_offers, isPreset);
}

int EditLooks::laterPresets() const
{
    return m_laterPresets;
}

EditLooks::Problem EditLooks::problem() const
{
    for (const QString &id : m_rows) {
        const auto fitting = m_tiles.value(id).fitting;
        if (fitting && (*fitting)->problem() != elea::bridge::FittingProblem::None)
            return toReason((*fitting)->problem());
    }
    return Problem::None;
}

bool EditLooks::isStyled() const
{
    return m_style.name.is_any;
}

int EditLooks::row() const
{
    return m_row;
}

QString EditLooks::styleName() const
{
    return m_style.name.is_any ? nameOf(m_style.name) : QString();
}

bool EditLooks::isCorrection() const
{
    return m_style.name.is_correction;
}

bool EditLooks::isExact() const
{
    return m_style.is_exact;
}

bool EditLooks::canChangeExact() const
{
    if (!m_style.name.is_any || m_style.name.is_correction)
        return false;
    const auto fitting = m_tiles.value(chosenId()).fitting;
    // What is no longer offered could not be fitted again.
    if (!m_style.is_exact)
        return !chosenId().isEmpty();
    return fitting && isCurrent() && (m_forMany ? (*fitting)->has_style() : (*fitting)->problem() == elea::bridge::FittingProblem::None);
}

bool EditLooks::canChangeStrength() const
{
    return m_style.can_change_strength;
}

QStringList EditLooks::notes() const
{
    const QString laid = toQString(m_style.offer);
    const auto offer = std::ranges::find_if(m_offers, [&](const StyleOffer &offer) { return toQString(offer.id) == laid; });
    if (laid.isEmpty() || offer == m_offers.end())
        return {};
    QStringList left;
    QStringList close;
    // Drawn, but only close to what the program the file is from would draw.
    for (const auto &note : offer->notes)
        (note.kind == PresetNoteKind::ParametricCurve ? close : left).append(describe(note));
    QStringList notes;
    if (!left.isEmpty())
        notes.append(tr("Left out, because %1 cannot draw it: %2.").arg(QGuiApplication::applicationDisplayName(), QLocale().createSeparatedList(left)));
    if (!close.isEmpty())
        notes.append(tr("Only close to the original: %1.").arg(QLocale().createSeparatedList(close)));
    return notes;
}

bool EditLooks::hasMoreThanExposure() const
{
    return m_hasMoreThanExposure;
}

bool EditLooks::isSavable() const
{
    return m_savable;
}

bool EditLooks::isSaving() const
{
    return m_saving;
}
