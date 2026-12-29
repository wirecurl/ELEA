#include "assetinfo.h"

#include "countries.h"
#include "datetexts.h"
#include "trimdraft.h"

#include <QFileInfo>
#include <QLocale>
#include <QThreadPool>
#include <QUrlQuery>

#include <algorithm>
#include <cmath>
#include <memory>
#include <utility>

using namespace Qt::StringLiterals;

namespace {

// Waits for the photo to settle while stepping through them, so not every one is fetched.
constexpr int kDelayMs = 150;

// Up to two decimals and none that are zero: 1.8, 26, 6.86.
QString number(double value)
{
    return QLocale().toString(std::round(value * 100) / 100, 'g', QLocale::FloatingPointShortest);
}

// Immich gives exposure times as fractions below a second and as numbers above.
QString exposureTime(const QString &text)
{
    if (text.isEmpty())
        return {};
    if (text.contains(u'/'))
        return text + u" s"_s;
    bool ok = false;
    const double seconds = text.toDouble(&ok);
    return (ok ? number(seconds) : text) + u" s"_s;
}

QString degrees(double value, const QString &positive, const QString &negative)
{
    return QLocale().toString(std::abs(value), 'f', 4) + u"° "_s + (value < 0 ? negative : positive);
}

} // namespace

QString cameraName(const QString &make, const QString &model)
{
    if (model.isEmpty())
        return make;
    const QString brand = make.section(u' ', 0, 0);
    if (brand.isEmpty() || model.startsWith(brand, Qt::CaseInsensitive))
        return model;
    return make + u' ' + model;
}

AssetInfo::AssetInfo(QObject *parent)
    : QObject(parent)
{
    m_delay.setSingleShot(true);
    m_delay.setInterval(kDelayMs);
    connect(&m_delay, &QTimer::timeout, this, &AssetInfo::fetch);
}

PhotoLibrary *AssetInfo::library() const
{
    return m_library;
}

void AssetInfo::setLibrary(PhotoLibrary *library)
{
    if (m_library == library)
        return;
    if (m_library)
        disconnect(m_library, nullptr, this, nullptr);
    m_library = library;
    // Fetched again without clearing first, so a change, or one that is undone, shows in place.
    if (m_library) {
        connect(m_library, &PhotoLibrary::changed, this, [this] {
            if (m_key >= 0) {
                ++m_generation;
                m_delay.start();
                readLocal();
            }
        });
    }
    emit libraryChanged();
    // Fetches the same asset again, from the new library.
    setKey(std::exchange(m_key, -1));
}

qint64 AssetInfo::key() const
{
    return m_key;
}

void AssetInfo::setKey(qint64 key)
{
    if (m_key == key)
        return;
    m_key = key;
    emit keyChanged();
    ++m_generation;
    if (m_key < 0 || !m_library) {
        m_delay.stop();
        clear(Status::None);
        return;
    }
    clear(Status::Loading);
    readLocal();
    m_delay.start();
}

QString AssetInfo::album() const
{
    return m_album;
}

void AssetInfo::setAlbum(const QString &album)
{
    if (m_album == album)
        return;
    m_album = album;
    emit albumChanged();
    // Tells the same asset anew, as this album shows it.
    setKey(std::exchange(m_key, -1));
}

bool AssetInfo::detailed() const
{
    return m_detailed;
}

void AssetInfo::setDetailed(bool detailed)
{
    if (m_detailed == detailed)
        return;
    m_detailed = detailed;
    emit detailedChanged();
    if (detailed && m_library && m_key >= 0 && m_status != Status::Ready)
        m_delay.start();
}

// Read from the local library, so it shows while the details are still on their way.
void AssetInfo::readLocal()
{
    try {
        const elea::bridge::Library &bridge = m_library->bridge();
        setAlbumEntry(m_album.isEmpty() ? elea::bridge::AlbumEntry{}
                                        : bridge.album_entry(toRust(m_album.toUtf8()), m_key));
        // The library knows nothing else of it.
        if (m_entry.album_only)
            return;
        setOrigin(bridge.origin(m_key));
        setFaces(bridge.faces(m_key));
        setEdit(bridge.edit_summary(m_key));
        setTrimming(bridge.trimming(m_key));
        setContents(bridge.contents(m_key));
        setLabels(bridge.labels(m_key));
    } catch (const rust::Error &) {
        // The asset went away; the next change clears the key.
        setAlbumEntry({});
        setOrigin({});
        setFaces({});
        setEdit({});
        setTrimming({});
        setContents({});
        setLabels({});
    }
}

void AssetInfo::setOrigin(const elea::bridge::Origin &origin)
{
    m_origin = origin;
    emit changed();
}

void AssetInfo::setAlbumEntry(const elea::bridge::AlbumEntry &entry)
{
    m_entry = entry;
    if (m_entry.album_only)
        m_status = Status::None;
    emit changed();
}

void AssetInfo::setFaces(const elea::bridge::PhotoFaces &faces)
{
    const QString before = geometry();
    m_found = faces;
    updateFaces();
    if (geometry() != before)
        emit geometryChanged();
}

void AssetInfo::setEdit(const elea::bridge::EditSummary &edit)
{
    m_edit = edit;
    emit changed();
}

void AssetInfo::setTrimming(const elea::bridge::Trimming &trimming)
{
    m_trimming = trimming;
    emit changed();
}

void AssetInfo::setContents(const elea::bridge::PhotoContents &contents)
{
    m_contents = contents;
    emit changed();
}

void AssetInfo::setLabels(const elea::bridge::PhotoLabels &labels)
{
    m_labels = labels;
    emit changed();
}

void AssetInfo::fetch()
{
    if (!m_library || m_key < 0 || m_entry.album_only || (!m_detailed && m_found.faces.empty()))
        return;
    const elea::bridge::Library *bridge = &m_library->bridge();
    PhotoLibrary *library = m_library;
    QPointer<AssetInfo> self(this);
    const qint64 key = m_key;
    const quint64 generation = m_generation;
    library->workers().start([bridge, library, self, key, generation] {
        auto result = std::make_shared<elea::bridge::DetailsResult>(bridge->details(key, namesInGerman()));
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, result, generation] {
                if (self && self->m_generation == generation)
                    self->setResult(*result);
            },
            Qt::QueuedConnection);
    });
}

void AssetInfo::setResult(const elea::bridge::DetailsResult &result)
{
    m_problem = toProblem(result.error);
    m_details = result.details;
    m_status = m_problem == PhotoLibrary::Problem::None ? Status::Ready : Status::Failed;
    emit changed();
    updateFaces();
}

void AssetInfo::clear(Status status)
{
    m_details = {};
    m_origin = {};
    m_entry = {};
    m_edit = {};
    m_trimming = {};
    m_contents = {};
    m_labels = {};
    m_problem = PhotoLibrary::Problem::None;
    m_status = status;
    emit changed();
    setFaces({});
}

AssetInfo::Status AssetInfo::status() const
{
    return m_status;
}

PhotoLibrary::Problem AssetInfo::problem() const
{
    return m_problem;
}

QString AssetInfo::libraryName() const
{
    if (!m_origin.known)
        return {};
    if (!m_origin.shared)
        return tr("Personal library");
    const QString name = toQString(m_origin.library_name);
    return name.isEmpty() ? tr("Shared library") : name;
}

QString AssetInfo::contributor() const
{
    if (!m_origin.known || !m_origin.shared || m_origin.contributor.empty())
        return {};
    return tr("Added by %1").arg(toQString(m_origin.contributor));
}

QString AssetInfo::addedToAlbum() const
{
    return m_entry.added_by.empty() ? QString() : tr("Added by %1").arg(toQString(m_entry.added_by));
}

bool AssetInfo::isAlbumOnly() const
{
    return m_entry.album_only;
}

bool AssetInfo::isUndated() const
{
    return m_entry.album_only && !m_entry.dated;
}

QString AssetInfo::fileName() const
{
    return toQString(m_details.file_name);
}

QString AssetInfo::format() const
{
    return QFileInfo(fileName()).suffix().toUpper();
}

std::pair<quint32, quint32> AssetInfo::size() const
{
    return m_entry.album_only ? std::pair(m_entry.width, m_entry.height) : std::pair(m_details.width, m_details.height);
}

QString AssetInfo::dimensions() const
{
    const auto [width, height] = size();
    return width > 0 && height > 0 ? u"%1 × %2"_s.arg(width).arg(height) : QString();
}

QString AssetInfo::megapixels() const
{
    const auto [width, height] = size();
    const double pixels = double(width) * height / 1e6;
    if (pixels <= 0)
        return {};
    const double rounded = pixels >= 10 ? std::round(pixels) : std::round(pixels * 10) / 10;
    return QLocale().toString(rounded, 'g', QLocale::FloatingPointShortest) + u" MP"_s;
}

QString AssetInfo::fileSize() const
{
    if (m_details.file_size == 0)
        return {};
    return QLocale().formattedDataSize(qint64(m_details.file_size), 1, QLocale::DataSizeSIFormat);
}

QString AssetInfo::caption() const
{
    return toQString(m_details.description);
}

QString AssetInfo::camera() const
{
    return cameraName(toQString(m_details.camera_make), toQString(m_details.camera_model));
}

QString AssetInfo::lens() const
{
    return toQString(m_details.lens_model);
}

QString AssetInfo::aperture() const
{
    return m_details.f_number > 0 ? u"ƒ/"_s + number(m_details.f_number) : QString();
}

QString AssetInfo::exposure() const
{
    return exposureTime(toQString(m_details.exposure_time));
}

QString AssetInfo::iso() const
{
    return m_details.iso > 0 ? u"ISO %1"_s.arg(m_details.iso) : QString();
}

QString AssetInfo::focalLength() const
{
    return m_details.focal_length > 0 ? number(m_details.focal_length) + u" mm"_s : QString();
}

QString AssetInfo::location() const
{
    QStringList parts;
    const QString code = toQString(m_details.country_code);
    const QString country = code.isEmpty() ? toQString(m_details.country) : countryName(code);
    for (const QString &text : {toQString(m_details.city), toQString(m_details.state), country}) {
        if (!text.isEmpty() && !parts.contains(text))
            parts.append(text);
    }
    return parts.join(u", "_s);
}

QGeoCoordinate AssetInfo::coordinate() const
{
    return m_details.has_location ? QGeoCoordinate(m_details.latitude, m_details.longitude) : QGeoCoordinate();
}

QString AssetInfo::coordinates() const
{
    return coordinatesText(coordinate());
}

QString AssetInfo::coordinatesText(const QGeoCoordinate &coordinate)
{
    if (!coordinate.isValid())
        return {};
    return degrees(coordinate.latitude(), tr("N", "north"), tr("S", "south")) + u", "_s
           + degrees(coordinate.longitude(), tr("E", "east"), tr("W", "west"));
}

QString AssetInfo::timeCorrection(const std::optional<elea::bridge::Moment> &original)
{
    return original ? tr("Corrected. In the file: %1").arg(momentText(*original))
                    : tr("Corrected. The file has no capture time.");
}

QString AssetInfo::correctedTime() const
{
    if (!m_details.time_corrected)
        return {};
    return timeCorrection(m_details.has_original_time ? std::optional(m_details.original_time) : std::nullopt);
}

QString AssetInfo::correctedLocation() const
{
    if (!m_details.location_corrected)
        return {};
    return m_details.has_original_location
        ? tr("Corrected. In the file: %1").arg(coordinatesText({m_details.original_latitude, m_details.original_longitude}))
        : tr("Corrected. The file has no location.");
}

QUrl AssetInfo::mapUrl() const
{
    if (!m_details.has_location)
        return {};
    const QString latitude = QString::number(m_details.latitude, 'f', 6);
    const QString longitude = QString::number(m_details.longitude, 'f', 6);
    QUrl url(u"https://www.openstreetmap.org/"_s);
    QUrlQuery query;
    query.addQueryItem(u"mlat"_s, latitude);
    query.addQueryItem(u"mlon"_s, longitude);
    url.setQuery(query);
    url.setFragment(u"map=15/%1/%2"_s.arg(latitude, longitude));
    return url;
}

QVariantList AssetInfo::people() const
{
    QVariantList people;
    for (const elea::bridge::PersonRef &person : m_details.people) {
        if (!person.name.empty())
            people.append(QVariantMap{{u"id"_s, toQString(person.id)}, {u"name"_s, toQString(person.name)}});
    }
    return people;
}

QVariantList AssetInfo::faces() const
{
    return m_faces;
}

QString AssetInfo::geometry() const
{
    return toQString(m_found.geometry);
}

bool AssetInfo::takesFrames() const
{
    return m_found.takes_frames;
}

AssetInfo::Edit AssetInfo::edit() const
{
    switch (m_edit.status) {
    case elea::bridge::EditStatus::Ready:
        return Edit::Drawn;
    case elea::bridge::EditStatus::Pending:
        return Edit::Pending;
    case elea::bridge::EditStatus::Failed:
        return Edit::NotDrawn;
    default:
        return Edit::NoEdit;
    }
}

bool AssetInfo::isEditShown() const
{
    return m_edit.shown;
}

bool AssetInfo::isEditedLater() const
{
    return m_edit.later;
}

QString AssetInfo::trim() const
{
    if (m_trimming.state == elea::bridge::TrimState::None)
        return {};
    return tr("%1 – %2 of %3 shows. The original stays as it is.")
        .arg(placeText(qint64(m_trimming.start_ms)), placeText(qint64(m_trimming.end_ms)), placeText(qint64(m_trimming.whole_ms)));
}

QString AssetInfo::trimNote() const
{
    switch (m_trimming.state) {
    case elea::bridge::TrimState::None:
        break;
    case elea::bridge::TrimState::Pending:
        return tr("The server is still making the shorter video. Until it is done, people you share it with cannot play it.");
    case elea::bridge::TrimState::Failed:
        return tr("The server could not make the shorter video, so people you share it with cannot play it. Save the trim again to retry.");
    case elea::bridge::TrimState::Ready:
        if (const qint64 delay = noticedDelay(m_trimming); delay > 0)
            return TrimDraft::delayText(delay);
        break;
    }
    return {};
}

QVariant AssetInfo::contents() const
{
    return PhotoLibrary::contentsOf(m_contents);
}

QVariant AssetInfo::labels() const
{
    if (!m_labels.known)
        return {};
    return QVariantMap{{u"stars"_s, m_labels.stars}, {u"keywords"_s, toStrings(m_labels.keywords)}};
}

void AssetInfo::updateFaces()
{
    QVariantList known;
    QVariantList unknown;
    QVariantList away;
    for (const elea::bridge::Face &face : m_found.faces) {
        const auto suggestion = std::ranges::find(m_details.suggestions, face.id, &elea::bridge::FaceSuggestion::face);
        // One the user named meanwhile needs no suggestion.
        const bool suggested = face.name.empty() && suggestion != m_details.suggestions.end();
        const QRectF place(face.place.left, face.place.top, face.place.width, face.place.height);
        const bool cutAway = place.width() <= 0 || place.height() <= 0;
        const bool drawn = face.drawn || std::ranges::find(m_details.drawn, face.id) != m_details.drawn.end();
        const QVariantMap entry{{u"id"_s, toQString(face.id)},
                                {u"person"_s, toQString(face.person_id)},
                                {u"name"_s, toQString(face.name)},
                                {u"suggested"_s, suggested ? toQString(suggestion->person) : QString()},
                                {u"suggestedName"_s, suggested ? toQString(suggestion->name) : QString()},
                                {u"place"_s, place},
                                {u"drawn"_s, drawn},
                                {u"cutAway"_s, cutAway},
                                {u"geometry"_s, geometry()}};
        if (!cutAway)
            (suggested || !face.name.empty() ? known : unknown).append(entry);
        else if (!face.name.empty())
            away.append(entry);
    }
    if (const QVariantList faces = known + unknown + away; faces != m_faces) {
        m_faces = faces;
        emit facesChanged();
    }
}
