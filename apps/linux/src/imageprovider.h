#pragma once

#include <QQuickAsyncImageProvider>
#include <QThreadPool>

class PhotoLibrary;

// Serves "image://asset/<key>/<size>/<version>", "image://asset/face/<id>/<version>" and
// "image://asset/picture/<version>", the signed-in user's profile picture, for the parts of the interface that show
// single images through Image items. The version only makes the address change with the picture. The size is small,
// regular, large or full, or one of a photo before it was edited: unedited, without the edit made on Elea; untouched,
// the file it came with an edit of; or uncropped, with its light and colour but neither turned nor cropped.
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
