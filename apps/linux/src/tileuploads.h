#pragma once

#include <QtGlobal>

#include <atomic>
#include <memory>

class QQuickWindow;

// The tiles of pictures that a window hands to the graphics card. All of its pictures share how many there may be with
// one frame, so that none waits for them.
class TileUploads
{
public:
    // About 8 megabytes.
    static constexpr int kPerFrame = 8;

    // To be called where the window lives.
    static std::shared_ptr<TileUploads> of(QQuickWindow *window);

    void beginFrame();
    // Whether there may be another one with this frame.
    bool isOpen() const { return m_inFrame < kPerFrame; }
    void add(qint64 bytes);
    void drop(qint64 bytes) { m_held -= bytes; }

    int inFrame() const { return m_inFrame; }
    // Since the window is there.
    qint64 tiles() const { return m_tiles; }
    qint64 bytes() const { return m_bytes; }
    // What is on the graphics card now, and the most there ever was.
    qint64 held() const { return m_held; }
    qint64 mostHeld() const { return m_mostHeld; }

private:
    // They are counted on the thread that renders and read on others.
    std::atomic<int> m_inFrame = 0;
    std::atomic<qint64> m_tiles = 0;
    std::atomic<qint64> m_bytes = 0;
    std::atomic<qint64> m_held = 0;
    std::atomic<qint64> m_mostHeld = 0;
};
