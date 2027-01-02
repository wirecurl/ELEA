#include "edithistory.h"

#include "datetexts.h"
#include "editlooks.h"

#include <QLocale>
#include <QThreadPool>

#include <algorithm>
#include <cmath>
#include <utility>

using namespace Qt::StringLiterals;

namespace {

using elea::bridge::Improvement;
using elea::bridge::LightSetting;
using elea::bridge::MaskJoining;
using elea::bridge::MaskKind;
using elea::bridge::Phrase;
using elea::bridge::PhraseKind;
using elea::bridge::Words;

// Of a picture in pixels: enough for a screen of twice the density.
constexpr std::uint32_t kSide = 96;

QString nameOf(LightSetting setting)
{
    switch (setting) {
    case LightSetting::Contrast:
        return EditHistory::tr("Contrast");
    case LightSetting::Highlights:
        return EditHistory::tr("Highlights");
    case LightSetting::Shadows:
        return EditHistory::tr("Shadows");
    case LightSetting::Whites:
        return EditHistory::tr("Whites");
    case LightSetting::Blacks:
        return EditHistory::tr("Blacks");
    case LightSetting::EvenLight:
        return EditHistory::tr("Even light");
    case LightSetting::Temperature:
        return EditHistory::tr("Temperature");
    case LightSetting::Tint:
        return EditHistory::tr("Tint");
    case LightSetting::Vibrance:
        return EditHistory::tr("Vibrance");
    case LightSetting::Saturation:
        return EditHistory::tr("Saturation");
    case LightSetting::Texture:
        return EditHistory::tr("Texture");
    case LightSetting::Clarity:
        return EditHistory::tr("Clarity");
    case LightSetting::Dehaze:
        return EditHistory::tr("Dehaze");
    case LightSetting::Sharpness:
        return EditHistory::tr("Sharpness");
    case LightSetting::Noise:
        return EditHistory::tr("Denoise");
    case LightSetting::ColorNoise:
        return EditHistory::tr("Colour noise");
    case LightSetting::Vignette:
        return EditHistory::tr("Vignette");
    case LightSetting::Grain:
        return EditHistory::tr("Grain");
    // The parts of ranges and tones are told as a whole.
    default:
        return EditHistory::tr("Exposure");
    }
}

QString number(double value, int digits)
{
    const double scale = std::pow(10, digits);
    return QLocale().toString(std::round(value * scale) / scale, 'g', QLocale::FloatingPointShortest);
}

QString styleOf(const Phrase &phrase)
{
    const QString text = toQString(phrase.text);
    QStringList parts;
    switch (phrase.kind) {
    case PhraseKind::Correction:
        parts.append(EditHistory::tr("Auto", "look"));
        break;
    case PhraseKind::Look:
        parts.append(EditHistory::tr("Look %1").arg(EditLooks::lookName(text)));
        break;
    case PhraseKind::ImportedLook:
        parts.append(EditHistory::tr("Look %1").arg(text));
        break;
    case PhraseKind::Preset:
        parts.append(EditHistory::tr("Preset “%1”").arg(text));
        break;
    default:
        parts.append(EditHistory::tr("Preset"));
        break;
    }
    if (phrase.value < 100)
        parts.append(number(phrase.value, 0) + u" %"_s);
    if (phrase.is_exact)
        parts.append(EditHistory::tr("not fitted"));
    const QString style = parts.join(u", "_s);
    return phrase.is_copied ? EditHistory::tr("%1, from another photo").arg(style) : style;
}

QString withSign(double value, int digits)
{
    return (value > 0 ? QLocale().positiveSign() : QString()) + number(value, digits);
}

QString perspectiveOf(const Phrase &phrase)
{
    QStringList ways;
    if (phrase.value != 0)
        ways.append(EditHistory::tr("Vertical") + u' ' + withSign(phrase.value, 0));
    if (phrase.across != 0)
        ways.append(EditHistory::tr("Horizontal") + u' ' + withSign(phrase.across, 0));
    return EditHistory::tr("Perspective: %1").arg(ways.join(u" / "_s));
}

QString kindOf(MaskKind kind)
{
    if (kind == MaskKind::Gradient)
        return EditHistory::tr("Gradient");
    if (kind == MaskKind::Subject)
        return EditHistory::tr("Subject");
    if (kind == MaskKind::Background)
        return EditHistory::tr("Background");
    if (kind == MaskKind::Sky)
        return EditHistory::tr("Sky");
    if (kind == MaskKind::AroundSky)
        return EditHistory::tr("Everything but the sky");
    if (kind == MaskKind::Person)
        return EditHistory::tr("Person");
    if (kind == MaskKind::AroundPerson)
        return EditHistory::tr("Everything but one person");
    if (kind == MaskKind::Everyone)
        return EditHistory::tr("All people");
    if (kind == MaskKind::AroundEveryone)
        return EditHistory::tr("Everything but the people");
    return kind == MaskKind::Circle ? EditHistory::tr("Circle") : EditHistory::tr("Brush");
}

QString improvementOf(const Phrase &phrase)
{
    const auto name = [&phrase] {
        switch (phrase.improvement) {
        case Improvement::Bluer:
            return EditHistory::tr("Bluer");
        case Improvement::Dramatic:
            return EditHistory::tr("Dramatic");
        case Improvement::Evening:
            return EditHistory::tr("Evening light");
        case Improvement::Brighter:
            return EditHistory::tr("Brighter");
        case Improvement::StandOut:
            return EditHistory::tr("Stand out");
        case Improvement::GreyAround:
            return EditHistory::tr("Rest in grey");
        }
        return QString();
    };
    return kindOf(phrase.mask) + u": "_s + name();
}

QString maskOf(const Phrase &phrase)
{
    const QString number = QLocale().toString(phrase.number);
    if (phrase.mask == MaskKind::AroundPerson)
        return EditHistory::tr("Everything but person %1").arg(number);
    return kindOf(phrase.mask) + u' ' + number;
}

QString shapeAdded(const Phrase &phrase)
{
    QString words = EditHistory::tr("%1: %2 added");
    if (phrase.joining == MaskJoining::Subtract)
        words = EditHistory::tr("%1: %2 subtracted");
    else if (phrase.joining == MaskJoining::Within)
        words = EditHistory::tr("%1: only within (%2)");
    return words.arg(maskOf(phrase), kindOf(phrase.shape));
}

QString toText(const Phrase &phrase)
{
    switch (phrase.kind) {
    case PhraseKind::Nothing:
        return EditHistory::tr("No change");
    case PhraseKind::Unknown:
        return EditHistory::tr("Something only a newer version knows");
    case PhraseKind::Reset:
        return EditHistory::tr("Reset");
    case PhraseKind::Undone:
        return EditHistory::tr("Undone");
    case PhraseKind::TakenOver:
        return EditHistory::tr("Taken over from a merged duplicate");
    case PhraseKind::Copied:
        return EditHistory::tr("Light and colour of another photo");
    case PhraseKind::Back:
        return EditHistory::tr("Back to the version of %1").arg(savedText(phrase.time));
    case PhraseKind::Mirrored:
        return EditHistory::tr("Mirrored");
    case PhraseKind::Turned:
        return EditHistory::tr("Turned");
    case PhraseKind::Straightened:
        return EditHistory::tr("Straightened by %1°").arg(number(phrase.value, 1));
    case PhraseKind::StraightenedNot:
        return EditHistory::tr("No longer straightened");
    case PhraseKind::Perspective:
        return perspectiveOf(phrase);
    case PhraseKind::PerspectiveNot:
        return EditHistory::tr("Perspective removed");
    case PhraseKind::Cropped:
        return EditHistory::tr("Cropped");
    case PhraseKind::CroppedTo:
        return EditHistory::tr("Cropped to %1").arg(toQString(phrase.text));
    case PhraseKind::CroppedNot:
        return EditHistory::tr("Crop removed");
    case PhraseKind::Correction:
    case PhraseKind::Look:
    case PhraseKind::ImportedLook:
    case PhraseKind::Preset:
    case PhraseKind::UnnamedPreset:
        return styleOf(phrase);
    case PhraseKind::StyleRemoved:
        return EditHistory::tr("Look removed");
    case PhraseKind::Amount:
        return nameOf(phrase.setting) + u' ' + withSign(phrase.value, 2);
    case PhraseKind::Curve:
        return EditHistory::tr("Tone curve");
    case PhraseKind::Ranges:
        return EditHistory::tr("Colour ranges");
    case PhraseKind::Grading:
        return EditHistory::tr("Colour grading");
    case PhraseKind::MaskAdded:
        return EditHistory::tr("%1 added").arg(maskOf(phrase));
    case PhraseKind::MaskRemoved:
        return EditHistory::tr("%1 removed").arg(maskOf(phrase));
    case PhraseKind::MaskAmount:
        return maskOf(phrase) + u": "_s + nameOf(phrase.setting) + u' ' + withSign(phrase.value, 2);
    case PhraseKind::MaskChanged:
        return EditHistory::tr("%1 changed").arg(maskOf(phrase));
    case PhraseKind::ShapeAdded:
        return shapeAdded(phrase);
    case PhraseKind::ShapeRemoved:
        return EditHistory::tr("%1: %2 removed").arg(maskOf(phrase), kindOf(phrase.shape));
    case PhraseKind::Improved:
        return improvementOf(phrase) + u", "_s + number(phrase.value, 0) + u" %"_s;
    case PhraseKind::ImprovementRemoved:
        return EditHistory::tr("%1 removed").arg(improvementOf(phrase));
    case PhraseKind::SpotsAdded:
        return EditHistory::tr("%Ln spot(s) retouched", nullptr, int(phrase.number));
    case PhraseKind::SpotsRemoved:
        return EditHistory::tr("%Ln retouched spot(s) removed", nullptr, int(phrase.number));
    case PhraseKind::SpotChanged:
        return EditHistory::tr("Retouched spot changed");
    case PhraseKind::EyesAdded:
        return EditHistory::tr("%Ln red eye(s) corrected", nullptr, int(phrase.number));
    case PhraseKind::EyesRemoved:
        return EditHistory::tr("Correction of %Ln red eye(s) removed", nullptr, int(phrase.number));
    case PhraseKind::EyeChanged:
        return EditHistory::tr("Correction of a red eye changed");
    }
    return {};
}

QString toText(const Words &words)
{
    QStringList phrases;
    for (const Phrase &phrase : words.phrases)
        phrases.append(toText(phrase));
    const QString text = phrases.join(u", "_s);
    return words.more > 0 ? EditHistory::tr("%1 and %n more", nullptr, int(words.more)).arg(text) : text;
}

} // namespace

EditHistory::EditHistory(QObject *parent)
    : HistoryModel(parent)
{
}

EditHistory::~EditHistory()
{
    if (m_stopped)
        *m_stopped = true;
}

int EditHistory::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(m_rows.size());
}

QVariant EditHistory::data(const QModelIndex &index, int role) const
{
    if (!checkIndex(index, CheckIndexOption::IndexIsValid))
        return {};
    const Row &row = m_rows[size_t(index.row())];
    switch (role) {
    case TitleRole:
        return row.title;
    case DetailRole:
        return row.detail;
    case SavedRole:
        return row.saved;
    case PictureRole:
        return row.picture;
    case CurrentRole:
        return row.current;
    case UsableRole:
        return (*row.stage)->is_known();
    case StepRole:
        return row.isStep;
    case StepsRole:
        return row.steps;
    case OpenRole:
        return row.open;
    case KeptAsRole:
        return row.keptAs;
    case KeepableRole:
        return row.state != nullptr || !row.keptAs.isEmpty();
    default:
        return {};
    }
}

PhotoEditor *EditHistory::editor() const
{
    return m_editor;
}

void EditHistory::setEditor(PhotoEditor *editor)
{
    if (m_editor == editor)
        return;
    if (m_editor)
        m_editor->disconnect(this);
    m_editor = editor;
    if (m_editor) {
        connect(m_editor, &PhotoEditor::opened, this, &EditHistory::reopen);
        connect(m_editor, &PhotoEditor::changed, this, &EditHistory::list);
        const auto stay = [this] { ++m_choice; };
        connect(m_editor, &PhotoEditor::edited, this, stay);
        connect(m_editor, &PhotoEditor::saving, this, stay);
    }
    emit editorChanged();
    reopen();
}

bool EditHistory::isActive() const
{
    return m_active;
}

void EditHistory::setActive(bool active)
{
    if (m_active == active)
        return;
    m_active = active;
    emit activeChanged();
    if (!m_active && m_stopped)
        *m_stopped = true;
    if (m_active && !m_history)
        load();
    // The photo may have changed since.
    list();
}

PhotoVersions *EditHistory::versions() const
{
    return m_versions;
}

void EditHistory::setVersions(PhotoVersions *versions)
{
    if (m_versions == versions)
        return;
    if (m_versions)
        m_versions->disconnect(this);
    m_versions = versions;
    if (m_versions)
        connect(m_versions, &PhotoVersions::listed, this, &EditHistory::list);
    emit versionsChanged();
    list();
}

bool EditHistory::isLoading() const
{
    return m_loading;
}

PhotoLibrary::Problem EditHistory::problem() const
{
    return m_problem;
}

// Another photo, or none.
void EditHistory::reopen()
{
    if (PhotoLibrary *library = m_editor ? m_editor->library() : nullptr; m_library != library) {
        if (m_library)
            m_library->disconnect(this);
        m_library = library;
        if (m_library)
            connect(m_library, &PhotoLibrary::refreshingChanged, this, &EditHistory::retry);
    }
    ++m_generation;
    ++m_choice;
    m_loading = false;
    m_problem = PhotoLibrary::Problem::None;
    m_history.reset();
    m_open.clear();
    beginResetModel();
    m_rows.clear();
    endResetModel();
    emit loaded();
    if (m_active) {
        load();
        list();
    }
}

void EditHistory::load()
{
    if (m_loading || !m_library || !m_editor || m_editor->status() != PhotoEditor::Status::Ready)
        return;
    m_loading = true;
    m_problem = PhotoLibrary::Problem::None;
    emit loaded();
    PhotoLibrary *library = m_library;
    const elea::bridge::Library *bridge = &library->bridge();
    const QSize size = m_editor->photo().toSize();
    library->workers().start([bridge, library, self = QPointer<EditHistory>(this), key = m_editor->key(), size,
                              generation = m_generation] {
        auto result = std::make_shared<elea::bridge::OpenedHistory>(
            bridge->edit_history(key, std::uint32_t(size.width()), std::uint32_t(size.height())));
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, result, generation] {
                if (self && self->m_generation == generation)
                    self->setResult(std::move(*result));
            },
            Qt::QueuedConnection);
    });
}

void EditHistory::setResult(elea::bridge::OpenedHistory opened)
{
    m_loading = false;
    m_problem = toProblem(opened.error);
    if (m_problem == PhotoLibrary::Problem::None)
        m_history = std::move(opened.history);
    emit loaded();
    list();
}

// The server may be back.
void EditHistory::retry()
{
    if (m_active && m_problem != PhotoLibrary::Problem::None && !m_library->refreshing()
        && m_library->problem() == PhotoLibrary::Problem::None)
        load();
}

std::vector<EditHistory::Row> EditHistory::build() const
{
    const auto steps = m_editor->settings().steps();
    const auto words = steps->words();
    const std::uint32_t at = m_editor->settings().step();
    const auto keep = [](Stage stage) { return std::make_shared<const Stage>(std::move(stage)); };

    std::vector<Row> rows;
    for (std::uint32_t step = std::uint32_t(words.size()) - 1; step > 0; --step) {
        rows.push_back({.id = u"step:%1"_s.arg(step), .title = toText(words[step]), .current = at == step, .step = step,
                        .stage = keep(steps->stage(step))});
    }
    const auto opened = keep(steps->stage(0));
    const auto original = keep(elea::bridge::original_stage());
    const auto versions = m_history ? (*m_history)->versions() : rust::Vec<elea::bridge::HistoryVersion>();
    // What the photo was opened with is the first step at the same time, unless it is not on the server yet.
    const auto newest = versions.empty() ? original : keep((*m_history)->stage_of(std::uint32_t(versions.size()) - 1, -1));
    const bool isNewest = m_history && (*newest)->is_same(**opened);
    if (!isNewest && !m_loading)
        rows.push_back({.id = u"step:0"_s, .title = tr("As it was opened"), .current = at == 0, .step = 0, .stage = opened});
    if (!m_history)
        return rows;

    const auto first = isNewest ? std::optional<std::uint32_t>(0) : std::nullopt;
    for (std::uint32_t index = std::uint32_t(versions.size()); index-- > 0;) {
        const auto &version = versions[index];
        const bool isLast = index == versions.size() - 1;
        const bool open = m_open.contains(version.id);
        const QString id = u"version:%1"_s.arg(version.id);
        rows.push_back({.id = id, .title = toText(version.words),
                        .detail = detailOf(toQString(version.author), version.created_at, version.is_undone), .saved = true,
                        .current = at == 0 && isLast && isNewest, .steps = int(version.steps.size()), .open = open,
                        .step = isLast ? first : std::nullopt, .version = version.id,
                        .stage = keep((*m_history)->stage_of(index, -1))});
        name(rows.back(), index, toQString(version.name));
        for (std::size_t step = open ? version.steps.size() : 0; step-- > 0;) {
            rows.push_back({.id = u"%1/%2"_s.arg(id).arg(step), .title = toText(version.steps[step]), .saved = true,
                            .isStep = true, .version = version.id,
                            .stage = keep((*m_history)->stage_of(index, std::int32_t(step)))});
        }
    }
    rows.push_back({.id = u"original"_s, .title = tr("Original"), .saved = true,
                    .current = at == 0 && versions.empty() && isNewest,
                    .step = versions.empty() ? first : std::nullopt, .stage = original});
    return rows;
}

// Says what a saved version is kept as, or that it can be. `named` is what the server called it.
void EditHistory::name(Row &row, std::uint32_t version, const QString &named) const
{
    if (!m_versions || m_versions->rowCount() == 0)
        return;
    const auto state = std::make_shared<const PhotoVersions::State>((*m_history)->state_of(version));
    if ((*row.stage)->is_known()) {
        row.keptAs = m_versions->nameOf(**state);
        if (!(*state)->is_original())
            row.state = state;
    } else if (m_versions->names().contains(named)) {
        // What is known of it here is not all there is to compare.
        row.keptAs = named;
    }
    if (!row.keptAs.isEmpty()) {
        row.detail = row.title + u" · "_s + row.detail;
        row.title = row.keptAs;
    }
}

// Brings the rows up to date. Those that stay keep their place, and with it the focus.
void EditHistory::list()
{
    if (!m_active || !m_editor || m_editor->status() != PhotoEditor::Status::Ready)
        return;
    std::vector<Row> rows = build();
    QHash<QString, const Row *> before;
    for (const Row &row : m_rows)
        before.insert(row.id, &row);
    for (Row &row : rows) {
        if (const Row *known = before.value(row.id); known && (*known->stage)->is_same(**row.stage))
            row.picture = known->picture;
    }

    const auto isSame = [](const Row &one, const Row &other) { return one.id == other.id; };
    const auto start = std::ranges::mismatch(m_rows, rows, isSame).in1 - m_rows.begin();
    std::ptrdiff_t end = 0;
    const std::ptrdiff_t most = std::min(std::ssize(m_rows), std::ssize(rows)) - start;
    while (end < most && isSame(*(m_rows.end() - end - 1), *(rows.end() - end - 1)))
        ++end;
    if (const auto last = std::ssize(m_rows) - end; last > start) {
        beginRemoveRows({}, int(start), int(last) - 1);
        m_rows.erase(m_rows.begin() + start, m_rows.begin() + last);
        endRemoveRows();
    }
    if (const auto last = std::ssize(rows) - end; last > start) {
        beginInsertRows({}, int(start), int(last) - 1);
        m_rows = std::move(rows);
        endInsertRows();
    } else {
        m_rows = std::move(rows);
    }
    if (!m_rows.empty())
        emit dataChanged(index(0), index(int(m_rows.size()) - 1));
    draw();
}

// Draws what has no picture yet.
void EditHistory::draw()
{
    if (m_stopped)
        *m_stopped = true;
    const auto room = m_editor->darkroom()->room();
    std::vector<std::pair<QString, std::shared_ptr<const Stage>>> missing;
    for (const Row &row : m_rows) {
        if (row.picture.isNull() && (*row.stage)->is_known())
            missing.emplace_back(row.id, row.stage);
    }
    if (!room || missing.empty())
        return;
    m_stopped = std::make_shared<std::atomic_bool>(false);
    PhotoLibrary *library = m_library;
    const elea::bridge::Library *bridge = &library->bridge();
    library->workers().start([bridge, library, self = QPointer<EditHistory>(this), key = m_editor->key(), missing, room, stopped = m_stopped] {
        for (const auto &[id, stage] : missing) {
            if (*stopped)
                return;
            QImage picture;
            try {
                picture = toQImage(bridge->stage_tile(key, **room, **stage, kSide));
            } catch (const rust::Error &) {
                // It can still be gone back to without one.
                continue;
            }
            QMetaObject::invokeMethod(
                library, [self, stopped, id, picture] {
                    if (!self || *stopped)
                        return;
                    const auto row = std::ranges::find(self->m_rows, id, &Row::id);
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

void EditHistory::choose(int row)
{
    if (!m_editor || row < 0 || row >= rowCount())
        return;
    const quint64 choice = ++m_choice;
    // The change lists the rows anew.
    const auto stage = m_rows[size_t(row)].stage;
    const auto room = m_editor->darkroom()->room();
    if (const auto step = m_rows[size_t(row)].step) {
        emit m_editor->leapt();
        m_editor->change([&](elea::bridge::Editor &editor) { editor.go_to(*step); });
    } else if (!room || (*room)->knows_subject_of(**stage)) {
        goBackTo(*stage);
    } else {
        PhotoLibrary *library = m_library;
        const elea::bridge::Library *bridge = &library->bridge();
        library->workers().start([bridge, library, self = QPointer<EditHistory>(this), key = m_editor->key(), room, stage,
                                  choice] {
            const PhotoLibrary::Problem problem = toProblem(bridge->learn_subject_of(key, **room, **stage));
            // The library outlives its workers; this object may not.
            QMetaObject::invokeMethod(
                library, [self, stage, problem, choice] {
                    if (!self || self->m_choice != choice)
                        return;
                    if (problem == PhotoLibrary::Problem::None)
                        self->goBackTo(*stage);
                    else
                        emit self->refused(problem);
                },
                Qt::QueuedConnection);
        });
    }
}

void EditHistory::goBackTo(const Stage &stage)
{
    emit m_editor->leapt();
    m_editor->change([&](elea::bridge::Editor &editor) { editor.go_back_to(*stage); });
}

QString EditHistory::suggestedName(int row) const
{
    if (!m_versions || row < 0 || row >= rowCount() || !m_rows[size_t(row)].state)
        return {};
    return m_versions->suggestedName(**m_rows[size_t(row)].state, m_versions->names());
}

bool EditHistory::keep(int row, const QString &name)
{
    return m_versions && row >= 0 && row < rowCount() && m_rows[size_t(row)].state
        && m_versions->keep(name, **m_rows[size_t(row)].state);
}

void EditHistory::setOpen(int row, bool open)
{
    if (row < 0 || row >= rowCount())
        return;
    const Row &version = m_rows[size_t(row)];
    if (version.steps == 0 || version.open == open)
        return;
    if (open)
        m_open.insert(version.version);
    else
        m_open.remove(version.version);
    list();
}
