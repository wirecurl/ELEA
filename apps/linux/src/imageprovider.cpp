#include "imageprovider.h"

#include "photolibrary.h"

#include <QQuickTextureFactory>
#include <QRunnable>

using namespace Qt::StringLiterals;

namespace {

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
                QImage image = toQImage(load());
                if (requestedSize.isValid() && !image.isNull())
                    image = image.scaled(requestedSize, Qt::KeepAspectRatio, Qt::SmoothTransformation);
                response->finish(std::move(image), {});
            } catch (const rust::Error &error) {
                response->finish({}, QString::fromUtf8(error.what()));
            }
        });
        return response;
    };
    const QStringList parts = id.split(u'/');
    const auto &bridge = m_library.bridge();
    if (parts.size() == 2 && parts[0] == u"face"_s) {
        return serve([&bridge, person = parts[1].toUtf8()] {
            return bridge.face({person.constData(), size_t(person.size())});
        });
    }
    // The version only makes the address change with the picture.
    if (parts.size() == 2 && parts[0] == u"picture"_s)
        return serve([&bridge] { return bridge.picture(); });
    bool valid = parts.size() == 2;
    const qint64 key = valid ? parts[0].toLongLong(&valid) : 0;
    static const QHash<QString, elea::bridge::ImageSize> kSizes{{u"small"_s, elea::bridge::ImageSize::Small},
                                                                  {u"regular"_s, elea::bridge::ImageSize::Regular},
                                                                  {u"large"_s, elea::bridge::ImageSize::Large},
                                                                  {u"full"_s, elea::bridge::ImageSize::Full}};
    const auto size = valid ? kSizes.constFind(parts[1]) : kSizes.cend();
    if (size == kSizes.cend()) {
        // Queued, because the engine connects to finished() only after this returns.
        QMetaObject::invokeMethod(response, [response, id] { response->finish({}, u"Unknown image "_s + id); },
                                  Qt::QueuedConnection);
        return response;
    }
    return serve([&bridge, key, size = *size] { return bridge.image(key, size).image; });
}
