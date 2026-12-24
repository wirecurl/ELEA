#include "imageprovider.h"

#include "photolibrary.h"

#include <QBuffer>
#include <QColorSpace>
#include <QImageReader>
#include <QQuickTextureFactory>
#include <QRunnable>

#include <algorithm>
#include <stdexcept>

using namespace Qt::StringLiterals;

namespace {

// About as many pixels as a screen has; the file of a photo may have many times that.
constexpr int kLongestSide = 3840;

QImage decoded(const elea::bridge::File &file)
{
    QByteArray bytes = QByteArray::fromRawData(reinterpret_cast<const char *>(file.bytes.data()), qsizetype(file.bytes.size()));
    QBuffer buffer(&bytes);
    buffer.open(QIODevice::ReadOnly);
    QImageReader reader(&buffer);
    reader.setAutoTransform(true);
    if (const QSize size = reader.size(); std::max(size.width(), size.height()) > kLongestSide)
        reader.setScaledSize(size.scaled(kLongestSide, kLongestSide, Qt::KeepAspectRatio));
    QImage image = reader.read();
    if (image.colorSpace().isValid())
        image.convertToColorSpace(QColorSpace::SRgb);
    return image;
}

class Response final : public QQuickImageResponse
{
public:
    void finish(QImage image, QString error)
    {
        // Runs on a pool thread; the response is read on the GUI thread after finished().
        m_image = std::move(image);
        m_error = std::move(error);
        emit finished();
    }

    QQuickTextureFactory *textureFactory() const override
    {
        return QQuickTextureFactory::textureFactoryForImage(m_image);
    }

    QString errorString() const override
    {
        return m_error;
    }

private:
    QImage m_image;
    QString m_error;
};

} // namespace

AssetImageProvider::AssetImageProvider(const PhotoLibrary &library)
    : m_library(library)
{
    m_pool.setMaxThreadCount(3);
}

AssetImageProvider::~AssetImageProvider()
{
    m_pool.waitForDone();
}

QQuickImageResponse *AssetImageProvider::requestImageResponse(const QString &id, const QSize &requestedSize)
{
    auto *response = new Response;
    // Loads on the pool, so the bridge call may block on the network.
    const auto serve = [this, response, requestedSize](auto load) {
        m_pool.start([response, requestedSize, load = std::move(load)] {
            try {
                QImage image = load();
                if (image.isNull())
                    throw std::runtime_error("The image cannot be decoded");
                // The graphics card enlarges just as well, without a large picture in memory.
                if (const QSize size = image.size(); requestedSize.isValid()
                    && (size.width() > requestedSize.width() || size.height() > requestedSize.height()))
                    image = image.scaled(requestedSize, Qt::KeepAspectRatio, Qt::SmoothTransformation);
                // As the graphics card takes it, or else the render thread converts it within a frame.
                image.convertTo(QImage::Format_RGBA8888_Premultiplied);
                response->finish(std::move(image), {});
            } catch (const std::exception &error) {
                response->finish({}, QString::fromUtf8(error.what()));
            }
        });
        return response;
    };
    const QStringList parts = id.split(u'/');
    const auto &bridge = m_library.bridge();
    if (parts.size() == 3 && parts[0] == u"face"_s) {
        return serve([&bridge, face = parts[1].toUtf8()] {
            return toQImage(bridge.face({face.constData(), size_t(face.size())}));
        });
    }
    if (parts.size() == 2 && parts[0] == u"picture"_s)
        return serve([&bridge] { return toQImage(bridge.picture()); });
    bool valid = parts.size() == 3;
    const qint64 key = valid ? parts[0].toLongLong(&valid) : 0;
    using elea::bridge::ImageSize;
    static const QHash<QString, ImageSize> kSizes{{u"small"_s, ImageSize::Small},
                                                  {u"regular"_s, ImageSize::Regular},
                                                  {u"large"_s, ImageSize::Large},
                                                  {u"full"_s, ImageSize::Full}};
    if (valid && parts[1] == u"kept"_s)
        return serve([&bridge, key] { return toQImage(bridge.kept_image(key, ImageSize::Full).image); });
    if (valid && parts[1] == u"first"_s) {
        return serve([&bridge, key] {
            try {
                return toQImage(bridge.kept_image(key, ImageSize::Regular).image);
            } catch (const rust::Error &) {
                return toQImage(bridge.image(key, ImageSize::Regular).image);
            }
        });
    }
    if (valid && parts[1] == u"unedited"_s)
        return serve([&bridge, key] { return toQImage(bridge.original(key)); });
    if (valid && parts[1] == u"untouched"_s)
        return serve([&bridge, key] { return decoded(bridge.untouched(key)); });
    const auto size = valid ? kSizes.constFind(parts[1]) : kSizes.cend();
    if (size == kSizes.cend()) {
        // Queued, because the engine connects to finished() only after this returns.
        QMetaObject::invokeMethod(response, [response, id] { response->finish({}, u"Unknown image "_s + id); },
                                  Qt::QueuedConnection);
        return response;
    }
    return serve([&bridge, key, size = *size] {
        try {
            return toQImage(bridge.image(key, size).image);
        } catch (const rust::Error &) {
            // Whoever shows a full one has to know, to try again.
            if (size == ImageSize::Full)
                throw;
            return toQImage(bridge.kept_image(key, size).image);
        }
    });
}
