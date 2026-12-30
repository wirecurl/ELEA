#include "fullpicture.h"

#include <QBuffer>
#include <QColorSpace>
#include <QImageReader>
#include <QThreadPool>

#include <algorithm>
#include <chrono>
#include <cmath>
#include <utility>

using namespace std::chrono_literals;

namespace {

// Between asking a server that is making a picture; each time half as long again. A large RAW takes it seconds.
constexpr auto kFirstWait = 500ms;
constexpr auto kLongestWait = 10000ms;
constexpr int kTries = 14;
// How far the shape of a picture may be off, for the whole pixels it has.
constexpr qreal kOff = 0.01;
// How long the smallest one of a scalable picture is at most.
constexpr int kSmallest = 256;

struct Loaded
{
    elea::bridge::FullSizeState state = elea::bridge::FullSizeState::Failed;
    elea::bridge::ErrorKind error = elea::bridge::ErrorKind::None;
    QImage image;
};

const rust::Vec<rust::String> &readTypes()
{
    static const rust::Vec<rust::String> types = [] {
        rust::Vec<rust::String> types;
        for (const QByteArray &type : QImageReader::supportedMimeTypes())
            types.push_back(rust::String(type.constData(), size_t(type.size())));
        return types;
    }();
    return types;
}

bool lies(const QImage &image, QSizeF shape)
{
    return !shape.isValid() || shape.isEmpty()
        || std::abs(image.width() * shape.height() / (image.height() * shape.width()) - 1) <= kOff;
}

// `types` are those this computer reads. Blocks on the network.
Loaded loaded(const elea::bridge::Library &bridge, qint64 key, bool unedited, rust::Slice<const rust::String> types,
              QSizeF shape, int most, bool wide, const std::atomic_bool &wanted)
{
    const elea::bridge::FullSize full = bridge.full_size(key, unedited, types);
    Loaded loaded{full.state, full.error, {}};
    if (full.state != elea::bridge::FullSizeState::Ready || !wanted)
        return loaded;
    loaded.image = FullPicture::decoded(
        QByteArray::fromRawData(reinterpret_cast<const char *>(full.file.data()), qsizetype(full.file.size())), most,
        wide);
    if (loaded.image.isNull() || !lies(loaded.image, shape))
        return {};
    return loaded;
}

// What the server made of a photo for a screen, or a smaller one that is kept. Blocks on the network.
Loaded previewed(const elea::bridge::Library &bridge, qint64 key, const std::atomic_bool &wanted)
{
    using elea::bridge::ImageSize;
    const auto shown = [](const elea::bridge::Rendition &rendition) {
        return toQImage(rendition.image).convertToFormat(QImage::Format_RGBX8888);
    };
    try {
        return {elea::bridge::FullSizeState::Ready, elea::bridge::ErrorKind::None,
                shown(bridge.image(key, ImageSize::Full))};
    } catch (const rust::Error &) {
        // What is kept is better than nothing.
    }
    Loaded smaller;
    try {
        if (wanted)
            smaller.image = shown(bridge.kept_image(key, ImageSize::Full));
    } catch (const rust::Error &) {
        // Nothing is.
    }
    return smaller;
}

} // namespace

FullPicture::FullPicture(QObject *parent)
    : QObject(parent)
{
    m_ask.setSingleShot(true);
    connect(&m_ask, &QTimer::timeout, this, &FullPicture::load);
    connect(this, &FullPicture::wantedChanged, this, &FullPicture::restart);
}

FullPicture::~FullPicture()
{
    if (m_wanted)
        *m_wanted = false;
}

PhotoLibrary *FullPicture::library() const
{
    return m_library;
}

void FullPicture::setLibrary(PhotoLibrary *library)
{
    if (m_library == library)
        return;
    if (m_library)
        m_library->disconnect(this);
    m_library = library;
    if (m_library) {
        connect(m_library, &PhotoLibrary::problemChanged, this, [this] {
            const bool missing = m_status == Status::Offline || (m_preview && m_status == Status::Failed);
            if (missing && m_library->problem() == PhotoLibrary::Problem::None)
                restart();
        });
    }
    emit wantedChanged();
}

qint64 FullPicture::key() const
{
    return m_key;
}

void FullPicture::setKey(qint64 key)
{
    if (std::exchange(m_key, key) != key)
        emit wantedChanged();
}

QString FullPicture::version() const
{
    return m_version;
}

void FullPicture::setVersion(const QString &version)
{
    if (m_version == version)
        return;
    m_version = version;
    emit wantedChanged();
}

bool FullPicture::isUnedited() const
{
    return m_unedited;
}

void FullPicture::setUnedited(bool unedited)
{
    if (std::exchange(m_unedited, unedited) != unedited)
        emit wantedChanged();
}

QSizeF FullPicture::shape() const
{
    return m_shape;
}

void FullPicture::setShape(QSizeF shape)
{
    if (std::exchange(m_shape, shape) != shape)
        emit wantedChanged();
}

int FullPicture::most() const
{
    return m_most;
}

void FullPicture::setMost(int most)
{
    if (std::exchange(m_most, most) != most)
        emit wantedChanged();
}

bool FullPicture::isWide() const
{
    return m_wide;
}

void FullPicture::setWide(bool wide)
{
    if (std::exchange(m_wide, wide) != wide)
        emit wantedChanged();
}

bool FullPicture::isPreview() const
{
    return m_preview;
}

void FullPicture::setPreview(bool preview)
{
    if (std::exchange(m_preview, preview) != preview)
        emit wantedChanged();
}

bool FullPicture::isScalable() const
{
    return m_scalable;
}

void FullPicture::setScalable(bool scalable)
{
    if (std::exchange(m_scalable, scalable) != scalable)
        emit wantedChanged();
}

FullPicture::Status FullPicture::status() const
{
    return m_status;
}

QSize FullPicture::pixels() const
{
    return image().size();
}

QImage FullPicture::image() const
{
    return m_levels.value(0);
}

QList<QImage> FullPicture::levels() const
{
    return m_levels;
}

void FullPicture::setImage(const QImage &image)
{
    m_ask.stop();
    if (m_wanted)
        *m_wanted = false;
    const QImage shown = image.convertToFormat(QImage::Format_RGBX8888);
    setStatus(Status::Ready, m_scalable ? halved(shown) : QList<QImage>{shown});
}

std::optional<std::chrono::milliseconds> FullPicture::waitAfter(int tries)
{
    if (tries >= kTries)
        return {};
    const auto wait = std::chrono::duration_cast<std::chrono::milliseconds>(kFirstWait * std::pow(1.5, tries - 1));
    return std::min(wait, std::chrono::milliseconds(kLongestWait));
}

QImage FullPicture::decoded(const QByteArray &file, int most, bool wide)
{
    QBuffer buffer;
    buffer.setData(file);
    buffer.open(QIODevice::ReadOnly);
    QImageReader reader(&buffer);
    reader.setAutoTransform(true);
    const QSize size = reader.size();
    const qreal pixels = qreal(size.width()) * size.height();
    if (most > 0 && pixels > most) {
        const qreal part = std::sqrt(most / pixels);
        reader.setScaledSize({std::max(int(size.width() * part), 1), std::max(int(size.height() * part), 1)});
    }
    QImage image = reader.read();
    if (!image.colorSpace().isValid())
        image.setColorSpace(QColorSpace::SRgb);
    image.convertToColorSpace(wide ? QColorSpace::DisplayP3 : QColorSpace::SRgb);
    image.convertTo(QImage::Format_RGBX8888);
    return image;
}

QList<QImage> FullPicture::halved(const QImage &image)
{
    QList<QImage> levels{image};
    while (std::max(levels.last().width(), levels.last().height()) > kSmallest) {
        const QSize size = levels.last().size();
        levels.append(levels.last().scaled((size.width() + 1) / 2, (size.height() + 1) / 2, Qt::IgnoreAspectRatio,
                                           Qt::SmoothTransformation));
    }
    return levels;
}

void FullPicture::restart()
{
    if (m_wanted)
        *m_wanted = false;
    m_tries = 0;
    const bool wants = m_library && m_key >= 0;
    if (wants)
        m_ask.start(0ms);
    else
        m_ask.stop();
    setStatus(wants ? Status::Loading : Status::None);
}

void FullPicture::load()
{
    if (!m_library)
        return;
    m_wanted = std::make_shared<std::atomic_bool>(true);
    PhotoLibrary *library = m_library;
    const elea::bridge::Library *bridge = &library->bridge();
    QThreadPool &workers = m_preview ? library->workers() : library->pictureWorker();
    workers.start([bridge, library, self = QPointer<FullPicture>(this), wanted = m_wanted, key = m_key,
                   unedited = m_unedited, shape = m_shape, most = m_most, wide = m_wide,
                   preview = m_preview, scalable = m_scalable] {
        if (!*wanted)
            return;
        const rust::Vec<rust::String> &types = readTypes();
        auto result = preview
            ? previewed(*bridge, key, *wanted)
            : loaded(*bridge, key, unedited, {types.data(), types.size()}, shape, most, wide, *wanted);
        // It came, but this computer cannot read it as well as the server, whose picture anyone can.
        if (!preview && *wanted && result.image.isNull() && result.state == elea::bridge::FullSizeState::Failed
            && result.error == elea::bridge::ErrorKind::None)
            result = loaded(*bridge, key, unedited, {}, shape, most, wide, *wanted);
        QList<QImage> levels;
        if (*wanted && !result.image.isNull())
            levels = scalable ? halved(result.image) : QList<QImage>{result.image};
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, wanted, levels, state = result.state, error = result.error] {
                if (self && *wanted)
                    self->take(state, error, levels);
            },
            Qt::QueuedConnection);
    });
}

void FullPicture::take(elea::bridge::FullSizeState state, elea::bridge::ErrorKind error, const QList<QImage> &levels)
{
    using State = elea::bridge::FullSizeState;
    switch (state) {
    case State::Ready:
        setStatus(Status::Ready, levels);
        return;
    case State::NotDrawn:
        setStatus(Status::Unmade);
        return;
    case State::Making:
        if (const auto wait = waitAfter(++m_tries)) {
            m_ask.start(*wait);
            return;
        }
        break;
    default:
        break;
    }
    const bool offline = error == elea::bridge::ErrorKind::Offline
        || (m_preview && m_library->problem() == PhotoLibrary::Problem::Offline);
    // A preview may come smaller than it was asked for.
    setStatus(offline                                                   ? Status::Offline
                  : error == elea::bridge::ErrorKind::OriginalsAway ? Status::OriginalsAway
                                                                    : Status::Failed,
              levels);
}

void FullPicture::setStatus(Status status, const QList<QImage> &levels)
{
    if (m_status == status && levels.isEmpty() && m_levels.isEmpty())
        return;
    m_status = status;
    m_levels = levels;
    emit changed();
}
