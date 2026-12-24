#pragma once

#include <QQuickAsyncImageProvider>
#include <QThreadPool>

class PhotoLibrary;

// Serves "image://asset/<key>/<size>/<version>", "image://asset/face/<id>/<version>" and
// "image://asset/picture/<version>", the signed-in user's profile picture, for the parts of the interface that show
// single images through Image items. The version only makes the address change with the picture. The size is small,
// regular, large or full, kept for a full one as far as this computer has it without asking the server, first for a
// regular one of what is here at once, or one of a photo before it was edited: unedited, without the edit made on Elea,
// or untouched, the file it came with an edit of. Where the server gives none of the small, regular or large ones, and
// always for kept and first, what is kept stands in for it: a smaller picture, or the photo as it was before its last
// edit. A picture is scaled down to the size an item asks for, never up.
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
