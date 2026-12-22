#pragma once

#include <QImage>
#include <QObject>

#include <atomic>
#include <condition_variable>
#include <deque>
#include <functional>
#include <mutex>
#include <thread>
#include <unordered_set>
#include <utility>
#include <vector>

// Small thumbnails serve dense zoom levels, where decoding more would be wasted; large ones keep
// big tiles sharp.
enum class ThumbnailSize { Small, Regular, Large };

// A request names an asset by its stable library key together with the size wanted, so decoded
// images stay valid when the timeline is reloaded and indices shift.
using ThumbnailKey = qint64;

constexpr ThumbnailKey thumbnailKey(qint64 asset, ThumbnailSize size)
{
    return asset * 3 + qint64(size);
}
constexpr qint64 thumbnailAsset(ThumbnailKey key)
{
    return key / 3;
}
constexpr ThumbnailSize thumbnailSize(ThumbnailKey key)
{
    return ThumbnailSize(key % 3);
}

// Decodes thumbnails on worker threads. Callers state what they want each frame; requests that
// are no longer wanted are dropped before decoding, so fast scrolling never builds a backlog.
class ThumbnailLoader : public QObject
{
    Q_OBJECT

public:
    // An image and the version of the asset's rendition it shows; see Assets::version().
    struct Decoded
    {
        QImage image;
        quint32 version = 0;
    };
    // Called on worker threads; returns a null image on failure.
    using Decoder = std::function<Decoded(qint64 asset, ThumbnailSize size)>;

    ThumbnailLoader(Decoder decoder, unsigned threads, QObject *parent = nullptr);
    ~ThumbnailLoader() override;

    // Replaces all pending requests. The first key is decoded first.
    void request(const std::vector<ThumbnailKey> &keys);
    // A null image marks a key that failed to decode.
    std::vector<std::pair<ThumbnailKey, Decoded>> takeReady();
    quint64 decodedCount() const;

signals:
    // Emitted from a worker thread when the ready list becomes non-empty.
    void ready();

private:
    void work(const std::stop_token &stop);

    const Decoder m_decoder;
    std::mutex m_mutex;
    std::condition_variable_any m_wake;
    std::deque<ThumbnailKey> m_queue;
    std::unordered_set<ThumbnailKey> m_inFlight;
    std::vector<std::pair<ThumbnailKey, Decoded>> m_ready;
    std::atomic<quint64> m_decoded = 0;
    std::vector<std::jthread> m_workers;
};
