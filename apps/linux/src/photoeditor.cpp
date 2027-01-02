#include "photoeditor.h"

#include "fullpicture.h"

#include <QThreadPool>

#include <algorithm>
#include <array>
#include <chrono>
#include <memory>

using namespace Qt::StringLiterals;
using namespace std::chrono_literals;

namespace {

using elea::bridge::CropRatio;

// How long to wait before a server that was out of reach is asked for the light behind a photo again.
constexpr std::array<std::chrono::milliseconds, 3> kLightPauses{2s, 10s, 30s};

PhotoEditor::Ratio toRatio(CropRatio ratio)
{
    switch (ratio) {
    case CropRatio::Original:
        return PhotoEditor::Ratio::Original;
    case CropRatio::Square:
        return PhotoEditor::Ratio::Square;
    case CropRatio::FourToThree:
        return PhotoEditor::Ratio::FourToThree;
    case CropRatio::ThreeToTwo:
        return PhotoEditor::Ratio::ThreeToTwo;
    case CropRatio::SixteenToNine:
        return PhotoEditor::Ratio::SixteenToNine;
    default:
        return PhotoEditor::Ratio::Free;
    }
}

CropRatio toBridge(PhotoEditor::Ratio ratio)
{
    switch (ratio) {
    case PhotoEditor::Ratio::Original:
        return CropRatio::Original;
    case PhotoEditor::Ratio::Square:
        return CropRatio::Square;
    case PhotoEditor::Ratio::FourToThree:
        return CropRatio::FourToThree;
    case PhotoEditor::Ratio::ThreeToTwo:
        return CropRatio::ThreeToTwo;
    case PhotoEditor::Ratio::SixteenToNine:
        return CropRatio::SixteenToNine;
    case PhotoEditor::Ratio::Free:
        break;
    }
    return CropRatio::Free;
}

elea::bridge::LightSection toBridge(PhotoEditor::Section section)
{
    switch (section) {
    case PhotoEditor::Section::Ranges:
        return elea::bridge::LightSection::Ranges;
    case PhotoEditor::Section::Grading:
        return elea::bridge::LightSection::Grading;
    case PhotoEditor::Section::Curves:
        break;
    }
    return elea::bridge::LightSection::Curves;
}

elea::bridge::LightSetting toBridge(PhotoEditor::ColourPart part)
{
    switch (part) {
    case PhotoEditor::ColourPart::Saturation:
        return elea::bridge::LightSetting::RangeSaturation;
    case PhotoEditor::ColourPart::Luminance:
        return elea::bridge::LightSetting::RangeLuminance;
    case PhotoEditor::ColourPart::Hue:
        break;
    }
    return elea::bridge::LightSetting::RangeHue;
}

} // namespace

PhotoEditor::PhotoEditor(QObject *parent)
    : QObject(parent)
    , m_editor(elea::bridge::new_editor(1, 1))
    , m_state(m_editor->state())
{
    connect(&m_darkroom, &Darkroom::developed, this, &PhotoEditor::developed);
    connect(&m_darkroom, &Darkroom::retouched, this, &PhotoEditor::changed);
    m_askForWide.setSingleShot(true);
    connect(&m_askForWide, &QTimer::timeout, this, &PhotoEditor::askForWide);
    m_askForLight.setSingleShot(true);
    connect(&m_askForLight, &QTimer::timeout, this, &PhotoEditor::askForLight);
    connect(&m_darkroom, &Darkroom::relit, this, &PhotoEditor::followLight);
}

PhotoLibrary *PhotoEditor::library() const
{
    return m_library;
}

qint64 PhotoEditor::key() const
{
    return m_key;
}

void PhotoEditor::setKey(qint64 key)
{
    if (m_key == key)
        return;
    m_key = key;
    ++m_generation;
    m_original.clear();
    m_problem = PhotoLibrary::Problem::None;
    m_status = m_key < 0 || !m_library ? Status::Closed : Status::Loading;
    m_editor = elea::bridge::new_editor(1, 1);
    m_darkroom.close();
    m_askForWide.stop();
    m_wideTries = 0;
    m_askForLight.stop();
    m_lightTries = 0;
    m_lightFailures = 0;
    emit opened();
    setState();
    if (m_status == Status::Closed)
        return;
    const elea::bridge::Library *bridge = &m_library->bridge();
    PhotoLibrary *library = m_library;
    QPointer<PhotoEditor> self(this);
    const quint64 generation = m_generation;
    library->workers().start([bridge, library, self, key, generation] {
        auto result = std::make_shared<elea::bridge::OpenedEditor>(bridge->open_editor(key));
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, result, generation] {
                if (self && self->m_generation == generation)
                    self->setResult(std::move(*result));
            },
            Qt::QueuedConnection);
    });
}

void PhotoEditor::setResult(elea::bridge::OpenedEditor opened)
{
    m_problem = toProblem(opened.error);
    m_status = m_problem == PhotoLibrary::Problem::None ? Status::Ready : Status::Failed;
    m_editor = std::move(opened.editor);
    if (m_library && m_status == Status::Ready) {
        m_original = m_library->imageSource(m_key, u"unedited"_s);
        if (m_key >= 0 && !opened.room->is_wide())
            askForWide();
        m_darkroom.open(m_library, std::move(opened.room), m_editor->light());
        if (m_key >= 0)
            askForLight();
    }
    // The photo first, so nothing shows it as it was before.
    setState();
    emit this->opened();
}

void PhotoEditor::askForWide()
{
    if (!m_library)
        return;
    const elea::bridge::Library *bridge = &m_library->bridge();
    PhotoLibrary *library = m_library;
    library->pictureWorker().start([bridge, library, self = QPointer(this), key = m_key, generation = m_generation] {
        auto wide = std::make_shared<elea::bridge::WideRoom>(bridge->wide_room(key));
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, wide, generation] {
                if (self && self->m_generation == generation)
                    self->setWide(std::move(*wide));
            },
            Qt::QueuedConnection);
    });
}

void PhotoEditor::setWide(elea::bridge::WideRoom wide)
{
    if (wide.state == elea::bridge::WideState::Ready) {
        m_darkroom.exchange(std::move(wide.room));
    } else if (wide.state == elea::bridge::WideState::Making) {
        if (const auto wait = FullPicture::waitAfter(++m_wideTries))
            m_askForWide.start(*wait);
    }
}

void PhotoEditor::askForLight()
{
    const auto room = m_darkroom.room();
    if (!m_library || !room)
        return;
    const elea::bridge::Library *bridge = &m_library->bridge();
    PhotoLibrary *library = m_library;
    library->pictureWorker().start([bridge, library, self = QPointer(this), key = m_key, isHeld = (*room)->has_light(),
                                    generation = m_generation] {
        auto behind = std::make_shared<elea::bridge::LightBehind>(bridge->light_behind(key, isHeld));
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, behind, generation] {
                if (self && self->m_generation == generation)
                    self->setLight(std::move(*behind));
            },
            Qt::QueuedConnection);
    });
}

void PhotoEditor::setLight(elea::bridge::LightBehind behind)
{
    switch (behind.state) {
    case elea::bridge::LightState::Ready:
    case elea::bridge::LightState::Refused:
        m_darkroom.relight(std::move(behind.light));
        break;
    case elea::bridge::LightState::Making:
        if (const auto wait = FullPicture::waitAfter(++m_lightTries))
            m_askForLight.start(*wait);
        break;
    case elea::bridge::LightState::Unknown:
        if (m_lightFailures < kLightPauses.size())
            m_askForLight.start(kLightPauses[m_lightFailures++]);
        break;
    default:
        break;
    }
}

void PhotoEditor::followLight()
{
    const auto room = m_darkroom.room();
    if ((*room)->has_light())
        m_editor->start_from_light();
    else
        m_editor->leave_light();
    setState();
}

void PhotoEditor::setState()
{
    m_state = m_editor->state();
    develop();
    emit changed();
    emit edited();
}

void PhotoEditor::learn(const elea::bridge::FoundSubject &found)
{
    m_darkroom.learnSubject(found);
    m_editor->use_subject(found);
    emit changed();
}

void PhotoEditor::learn(const elea::bridge::FoundPersons &persons)
{
    m_darkroom.learnPersons(persons);
}

void PhotoEditor::develop()
{
    m_darkroom.setLight(m_unretouched ? m_editor->light()->without_retouching() : m_editor->light());
}

bool PhotoEditor::isUnretouched() const
{
    return m_unretouched;
}

void PhotoEditor::setUnretouched(bool unretouched)
{
    if (m_unretouched == unretouched)
        return;
    m_unretouched = unretouched;
    develop();
    emit unretouchedChanged();
}

PhotoEditor::Status PhotoEditor::status() const
{
    return m_status;
}

PhotoLibrary::Problem PhotoEditor::problem() const
{
    return m_problem;
}

QString PhotoEditor::original() const
{
    return m_original;
}

bool PhotoEditor::isComplete() const
{
    const auto photo = m_darkroom.photo();
    return !photo || photo->complete;
}

bool PhotoEditor::isWide() const
{
    const auto photo = m_darkroom.photo();
    return photo && photo->isWide;
}

const elea::bridge::Editor &PhotoEditor::settings() const
{
    return *m_editor;
}

Darkroom *PhotoEditor::darkroom()
{
    return &m_darkroom;
}

QSizeF PhotoEditor::photo() const
{
    return {m_state.width, m_state.height};
}

QMatrix4x4 PhotoEditor::placing() const
{
    return toQMatrix(m_state.placing);
}

qreal PhotoEditor::straightened() const
{
    return m_state.straighten;
}

QSizeF PhotoEditor::frame() const
{
    return {m_state.frame_width, m_state.frame_height};
}

QRectF PhotoEditor::crop() const
{
    return {m_state.crop_left, m_state.crop_top, m_state.crop_width, m_state.crop_height};
}

QSize PhotoEditor::pixels() const
{
    return {int(m_state.pixel_width), int(m_state.pixel_height)};
}

PhotoEditor::Ratio PhotoEditor::ratio() const
{
    return toRatio(m_state.ratio);
}

bool PhotoEditor::isUpright() const
{
    return m_state.upright;
}

bool PhotoEditor::hasOrientation() const
{
    return m_state.has_orientation;
}

bool PhotoEditor::isCurved() const
{
    return m_editor->has_section(elea::bridge::LightSection::Curves);
}

bool PhotoEditor::isRanged() const
{
    return m_editor->has_section(elea::bridge::LightSection::Ranges);
}

bool PhotoEditor::isGraded() const
{
    return m_editor->has_section(elea::bridge::LightSection::Grading);
}

bool PhotoEditor::isColourKnown() const
{
    return m_editor->colour()->is_all_known();
}

QList<QList<QPointF>> PhotoEditor::histogram() const
{
    const auto photo = m_darkroom.photo();
    return photo ? photo->histogram : QList<QList<QPointF>>();
}

bool PhotoEditor::isPlain() const
{
    return m_state.plain;
}

bool PhotoEditor::isUnsaved() const
{
    return m_state.unsaved;
}

bool PhotoEditor::canUndo() const
{
    return m_state.can_undo;
}

bool PhotoEditor::canRedo() const
{
    return m_state.can_redo;
}

void PhotoEditor::turn(int quarters)
{
    m_editor->turn(std::uint8_t(quarters));
    setState();
}

void PhotoEditor::mirror()
{
    m_editor->mirror();
    setState();
}

void PhotoEditor::straighten(qreal degrees)
{
    m_editor->straighten(degrees);
    setState();
}

PhotoEditor::Levelling PhotoEditor::level(bool tilts)
{
    const auto room = m_darkroom.room();
    if (!room)
        return Levelling::Unclear;
    switch (change([&](elea::bridge::Editor &editor) { return editor.level(**room, tilts); })) {
    case elea::bridge::Levelling::Changed:
        return Levelling::Changed;
    case elea::bridge::Levelling::Level:
        return Levelling::Level;
    default:
        return Levelling::Unclear;
    }
}

PhotoEditor::Picked PhotoEditor::pickWhite(QPointF at)
{
    const auto room = m_darkroom.room();
    return room ? toPicked(change([&](elea::bridge::Editor &editor) { return editor.pick_white(**room, at.x(), at.y()); }))
                : Picked::Beside;
}

PhotoEditor::Picked PhotoEditor::toPicked(elea::bridge::Pick pick)
{
    switch (pick) {
    case elea::bridge::Pick::Done:
        return Picked::Done;
    case elea::bridge::Pick::TooBright:
        return Picked::TooBright;
    case elea::bridge::Pick::TooDark:
        return Picked::TooDark;
    case elea::bridge::Pick::TooColourful:
        return Picked::TooColourful;
    default:
        return Picked::Beside;
    }
}

QList<int> PhotoEditor::aim(QPointF at, ColourPart part)
{
    const auto room = m_darkroom.room();
    if (!room)
        return {};
    // Nothing changes yet.
    const elea::bridge::AimedRanges aimed = m_editor->aim(**room, at.x(), at.y(), toBridge(part));
    QList<int> ranges;
    for (const int range : {aimed.range, aimed.beside}) {
        if (range >= 0)
            ranges.append(range);
    }
    return ranges;
}

void PhotoEditor::moveAimed(qreal by)
{
    change([&](elea::bridge::Editor &editor) { editor.move_aimed(by); });
}

bool PhotoEditor::takesRatio(Ratio ratio) const
{
    return m_editor->takes_ratio(toBridge(ratio));
}

void PhotoEditor::setRatio(Ratio ratio)
{
    m_editor->set_ratio(toBridge(ratio));
    setState();
}

void PhotoEditor::setUpright(bool upright)
{
    m_editor->set_upright(upright);
    setState();
}

void PhotoEditor::grab()
{
    m_editor->grab();
}

void PhotoEditor::drag(int sideX, int sideY, qreal x, qreal y)
{
    m_editor->drag(std::int8_t(std::clamp(sideX, -1, 1)), std::int8_t(std::clamp(sideY, -1, 1)), x, y);
    setState();
}

void PhotoEditor::settle()
{
    m_editor->settle();
}

void PhotoEditor::resetSection(Section section)
{
    change([&](elea::bridge::Editor &editor) { editor.reset_section(toBridge(section)); });
}

bool PhotoEditor::copyColour()
{
    return m_library && m_library->bridge().copy_colour(*m_editor);
}

bool PhotoEditor::pasteColour()
{
    return m_library
        && change([this](elea::bridge::Editor &editor) { return m_library->bridge().paste_colour(editor); });
}

void PhotoEditor::reset()
{
    m_editor->reset();
    emit leapt();
    setState();
}

void PhotoEditor::expectDetail()
{
    m_darkroom.expectDetail();
}

void PhotoEditor::undo()
{
    m_editor->undo();
    emit leapt();
    setState();
}

void PhotoEditor::redo()
{
    m_editor->redo();
    emit leapt();
    setState();
}

QVariant PhotoEditor::save(const QString &name, const QString &earlier)
{
    if (!m_library || m_status != Status::Ready)
        return {};
    emit saving();
    if (name.isEmpty() && !m_editor->is_worth_saving())
        return QVariantMap{{u"count"_s, 0}, {u"undo"_s, QString()}, {u"plain"_s, isPlain()}};
    const elea::bridge::Library &bridge = m_library->bridge();
    const QVariant saved = m_library->reportEdited(
        name.isEmpty() ? bridge.save_edit(m_key, *m_editor)
                       : bridge.save_version(m_key, *m_editor, toRust(name.toUtf8()), toRust(earlier.toUtf8())));
    if (!saved.isValid())
        return {};
    QVariantMap result = saved.toMap();
    try {
        result.insert(u"plain"_s, m_library->bridge().edit_summary(m_key).status == elea::bridge::EditStatus::None);
    } catch (const rust::Error &) {
        // It is gone since a moment ago; what is said about it hardly matters.
        result.insert(u"plain"_s, false);
    }
    return result;
}
