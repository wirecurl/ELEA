#include "darkroom.h"

#include <QThreadPool>

#include <chrono>
#include <utility>

using namespace std::chrono_literals;

namespace {

// How long nothing may move until a table is made as finely as on the server.
constexpr auto kRest = 200ms;

template<typename T>
void drop(void *kept)
{
    delete static_cast<T *>(kept);
}

QImage toImage(elea::bridge::Texels texels)
{
    using Values = rust::Vec<float>;
    const int width = int(texels.width);
    const int height = int(texels.height);
    auto *values = new Values(std::move(texels.values));
    return {reinterpret_cast<const uchar *>(values->data()), width, height, width * qsizetype(4 * sizeof(float)),
            QImage::Format_RGBA32FPx4_Premultiplied, drop<Values>, values};
}

// Of what the room has of its photo, in the size of that unless it has another.
QImage picture(const std::shared_ptr<const rust::Box<elea::bridge::Darkroom>> &room, rust::Slice<const uint8_t> pixels,
               QSize size = {})
{
    using Room = std::shared_ptr<const rust::Box<elea::bridge::Darkroom>>;
    if (size.isEmpty())
        size = {int((*room)->width()), int((*room)->height())};
    return {pixels.data(), size.width(), size.height(), size.width() * qsizetype(4), QImage::Format_RGBX8888, drop<Room>,
            new Room(room)};
}

// The outlines of the areas under the bars of the three channels.
QList<QList<QPointF>> areas(const rust::Vec<float> &bars)
{
    constexpr size_t kChannels = 3;
    // Below the lowest bars. An outline that runs back along bars of nothing is drawn as nothing at all by the curve
    // renderer of Qt Quick Shapes.
    constexpr qreal kGround = 1.1;
    const size_t count = bars.size() / kChannels;
    QList<QList<QPointF>> areas;
    for (size_t channel = 0; channel < kChannels; ++channel) {
        QList<QPointF> area{{0, kGround}};
        area.reserve(qsizetype(count) + 3);
        for (size_t bar = 0; bar < count; ++bar)
            area.append({qreal(bar) / qreal(count - 1), 1 - qreal(bars[channel * count + bar])});
        area.append({1, kGround});
        area.append({0, kGround});
        areas.append(std::move(area));
    }
    return areas;
}

} // namespace

Darkroom::Darkroom(QObject *parent)
    : QObject(parent)
{
    m_rest.setSingleShot(true);
    m_rest.setInterval(kRest);
    connect(&m_rest, &QTimer::timeout, this, [this] { develop(true); });
    connect(&m_held, &HeldDown::letGo, this, [this] {
        if (m_next)
            develop(true);
    });
}

void Darkroom::open(PhotoLibrary *library, rust::Box<elea::bridge::Darkroom> room, rust::Box<elea::bridge::Light> light)
{
    close();
    m_library = library;
    m_room = std::make_shared<const rust::Box<elea::bridge::Darkroom>>(std::move(room));
    m_light = std::make_shared<const rust::Box<elea::bridge::Light>>(std::move(light));
    if (m_detailExpected)
        surveyDetail();
    develop(true);
}

void Darkroom::exchange(rust::Box<elea::bridge::Darkroom> room)
{
    exchangeFor({std::make_shared<const rust::Box<elea::bridge::Darkroom>>(std::move(room)),
                 m_next ? m_next->light : nullptr});
}

void Darkroom::relight(rust::Box<elea::bridge::SensorLight> light)
{
    exchangeFor({m_next ? m_next->room : nullptr,
                 std::make_shared<const rust::Box<elea::bridge::SensorLight>>(std::move(light))});
}

void Darkroom::exchangeFor(Next next)
{
    if (!m_room)
        return;
    m_next = std::make_shared<const Next>(std::move(next));
    if (!m_held.isAny())
        develop(true);
}

void Darkroom::close()
{
    ++m_generation;
    m_rest.stop();
    m_room.reset();
    m_next.reset();
    m_light.reset();
    m_busy = false;
    m_stale = false;
    if (std::exchange(m_photo, nullptr))
        emit developed();
}

void Darkroom::learnSubject(const elea::bridge::FoundSubject &found)
{
    if (m_room)
        (*m_room)->learn_subject(found);
    if (m_next && m_next->room)
        (*m_next->room)->learn_subject(found);
}

void Darkroom::learnPersons(const elea::bridge::FoundPersons &persons)
{
    if (m_room)
        (*m_room)->learn_persons(persons);
    if (m_next && m_next->room)
        (*m_next->room)->learn_persons(persons);
}

void Darkroom::setLight(rust::Box<elea::bridge::Light> light)
{
    if (!m_room || light->develops_as(**m_light))
        return;
    const bool waits = m_magnified && light->colours_as(**m_light);
    m_light = std::make_shared<const rust::Box<elea::bridge::Light>>(std::move(light));
    m_rest.start();
    if (waits)
        return;
    m_stale = true;
    develop(false);
}

void Darkroom::expectDetail()
{
    if (std::exchange(m_detailExpected, true) || !m_room)
        return;
    surveyDetail();
}

void Darkroom::setDrawing(bool drawing)
{
    if (m_drawing == drawing)
        return;
    m_drawing = drawing;
    if (!m_room)
        return;
    m_stale = true;
    m_rest.start();
    develop(false);
}

void Darkroom::setMagnified(bool magnified)
{
    m_magnified = magnified;
}

std::shared_ptr<const rust::Box<elea::bridge::Darkroom>> Darkroom::room() const
{
    return m_room;
}

std::shared_ptr<const DevelopedPhoto> Darkroom::photo() const
{
    return m_photo;
}

void Darkroom::surveyDetail()
{
    if (m_library)
        m_library->workers().start([room = m_room] { (*room)->survey_detail(); });
}

void Darkroom::develop(bool fine)
{
    if (!m_room || !m_library)
        return;
    if (m_busy) {
        // Comes back once that one is made; the fine one after another rest.
        if (fine)
            m_rest.start();
        return;
    }
    m_busy = true;
    m_stale = false;
    const auto next = m_held.isAny() ? nullptr : m_next;
    PhotoLibrary *library = m_library;
    const elea::bridge::Library *bridge = &library->bridge();
    QPointer<Darkroom> self(this);
    library->workers().start([bridge, library, self, before = m_room, next, light = m_light, fine,
                              drawing = m_drawing, known = next ? nullptr : m_photo, generation = m_generation] {
        using Room = const rust::Box<elea::bridge::Darkroom>;
        auto room = next && next->room ? next->room : before;
        if (room != before)
            (*room)->learn_subjects_of(**before);
        if (next && next->light)
            room = std::make_shared<Room>((*room)->lit(**next->light));
        else if (next)
            room = std::make_shared<Room>((*room)->lit_as(**before));
        auto shown = room;
        if (!(*room)->is_as(**light))
            shown = std::make_shared<Room>((*room)->redone(**light));
        auto photo = std::make_shared<DevelopedPhoto>();
        photo->development =
            std::make_shared<const rust::Box<elea::bridge::Development>>(bridge->develop(**shown, **light, fine));
        const auto &development = *photo->development;
        photo->complete = development->is_complete();
        photo->histogram = areas((*shown)->histogram(*development));
        photo->photo = picture(shown, (*shown)->pixels());
        photo->isWide = (*shown)->is_wide();
        photo->luminance = (*shown)->luminance();
        photo->healed = picture(shown, (*shown)->healed());
        if (drawing) {
            photo->drawn = toQImage((*shown)->drawn(*development));
        } else {
            // The light behind a photo is changed beside them.
            photo->tables = known && !known->tables.isNull() && development->has_tables_of(**known->development)
                ? known->tables
                : toImage(development->tables());
            photo->tableSize = int(development->table_size());
            if (development->is_lit()) {
                photo->codes = picture(shown, (*shown)->codes(),
                                       {int((*shown)->codes_width()), int((*shown)->codes_height())});
            }
            photo->relightSize = int(development->relight_size());
            if (photo->relightSize > 0)
                photo->relights = toImage(development->relights());
            const rust::Vec<float> places = development->relight_places();
            photo->relightPlaces.assign(places.begin(), places.end());
            photo->evenLight = development->even_light();
            photo->exposure = development->exposure();
            // The maps are the same for as long as the photo is.
            if (known && shown == room) {
                photo->lightMap = known->lightMap;
                photo->areas = known->areas;
                photo->fine = known->fine;
                photo->haze = known->haze;
                photo->brightness = known->brightness;
                photo->tints = known->tints;
            }
            if (photo->evenLight > 0 && photo->lightMap.isNull())
                photo->lightMap = toImage((*shown)->light_map());
            photo->detail = development->detail();
            if (development->needs_detail() && photo->areas.isNull()) {
                elea::bridge::DetailMap map = (*shown)->detail_map();
                photo->areas = toImage(std::move(map.areas));
                photo->fine = toQImage(map.fine);
                photo->haze = map.haze;
            }
            if (development->needs_brightness() && photo->brightness.isNull())
                photo->brightness = toImage((*shown)->brightness_map());
            if (development->needs_tints() && photo->tints.isNull())
                photo->tints = toImage((*shown)->tint_map());
            // Of a slider only the numbers change.
            if (known && !known->coverage.isNull() && development->covers_as(**known->development)) {
                photo->coverage = known->coverage;
                photo->subjects = known->subjects;
                photo->subjectCount = known->subjectCount;
                photo->maskSubjects = known->maskSubjects;
            } else {
                photo->coverage = toQImage(development->coverage());
                // The alpha is a mask like the other channels, by which none of them may be multiplied.
                photo->coverage.reinterpretAsFormat(QImage::Format_RGBA8888_Premultiplied);
                photo->subjectCount = int(development->subject_count());
                if (photo->subjectCount > 0)
                    photo->subjects = toImage(development->subject_maps());
                const rust::Vec<float> subjects = development->mask_subjects();
                photo->maskSubjects.assign(subjects.begin(), subjects.end());
            }
            const rust::Vec<float> ranges = development->mask_ranges();
            photo->maskRanges.assign(ranges.begin(), ranges.end());
            const rust::Vec<float> inversions = development->mask_inversions();
            photo->maskInversions.assign(inversions.begin(), inversions.end());
            const rust::Vec<float> tints = development->mask_tints();
            photo->maskTints.assign(tints.begin(), tints.end());
            const rust::Vec<float> amounts = development->mask_amounts();
            photo->maskAmounts.assign(amounts.begin(), amounts.end());
        }
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, shown, photo, next, generation, retouched = !(*room)->has_retouching_of(**light)] {
                if (!self || self->m_generation != generation)
                    return;
                self->m_busy = false;
                if (next && self->m_held.isAny()) {
                    // Taken hold of meanwhile, so it has to wait.
                    self->develop(false);
                    return;
                }
                self->m_photo = photo;
                self->m_room = shown;
                if (next) {
                    // Something else may have come meanwhile.
                    if (self->m_next == next)
                        self->m_next.reset();
                    if (self->m_detailExpected)
                        self->surveyDetail();
                }
                emit self->developed();
                if (retouched)
                    emit self->retouched();
                if (next && next->light)
                    emit self->relit();
                if (self->m_stale)
                    self->develop(false);
            },
            Qt::QueuedConnection);
    });
}
