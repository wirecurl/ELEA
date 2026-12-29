#include "tileuploads.h"

#include <QQuickWindow>

#include <algorithm>

namespace {

class WindowUploads final : public QObject
{
    Q_OBJECT

public:
    explicit WindowUploads(QQuickWindow *window)
        : QObject(window)
        , uploads(std::make_shared<TileUploads>())
    {
        // Comes from the thread that renders, before the first picture of the frame.
        connect(window, &QQuickWindow::beforeSynchronizing, this, [counted = uploads] { counted->beginFrame(); },
                Qt::DirectConnection);
    }

    const std::shared_ptr<TileUploads> uploads;
};

} // namespace

std::shared_ptr<TileUploads> TileUploads::of(QQuickWindow *window)
{
    auto *held = window->findChild<WindowUploads *>(Qt::FindDirectChildrenOnly);
    return (held ? held : new WindowUploads(window))->uploads;
}

void TileUploads::beginFrame()
{
    m_inFrame = 0;
}

void TileUploads::add(qint64 bytes)
{
    ++m_inFrame;
    ++m_tiles;
    m_bytes += bytes;
    m_held += bytes;
    m_mostHeld = std::max<qint64>(m_mostHeld, m_held);
}

#include "tileuploads.moc"
