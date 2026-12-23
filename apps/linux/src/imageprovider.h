#pragma once

#include <QQuickAsyncImageProvider>
#include <QThreadPool>

class PhotoLibrary;

// Serves "image://asset/<key>/<size>/<version>", size being small, regular, large or full,
// "image://asset/face/<id>/<version>" and "image://asset/picture/<version>", the signed-in user's
// profile picture, for the parts of the interface that show single images through Image items. The
// version only makes the address change with the picture.
class AssetImageProvider : public QQuickAsyncImageProvider
{
public:
    explicit AssetImageProvider(const PhotoLibrary &library);
    ~AssetImageProvider() override;

    QQuickImageResponse *requestImageResponse(const QString &id, const QSize &requestedSize) override;

private:
    const PhotoLibrary &m_library;
    QThreadPool m_pool;
};
