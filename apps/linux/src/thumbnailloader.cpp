#include "thumbnailloader.h"

ThumbnailLoader::ThumbnailLoader(Decoder decoder, unsigned threads, QObject *parent)
    : QObject(parent)
    , m_decoder(std::move(decoder))
{
    for (unsigned i = 0; i < threads; ++i)
        m_workers.emplace_back([this](const std::stop_token &stop) { work(stop); });
}

ThumbnailLoader::~ThumbnailLoader()
{
    // Join before members go away; workers touch the queue and emit signals until they stop.
    for (auto &worker : m_workers)
        worker.request_stop();
    m_wake.notify_all();
    m_workers.clear();
}

void ThumbnailLoader::request(const std::vector<ThumbnailKey> &keys)
{
    {
        std::scoped_lock lock(m_mutex);
        std::unordered_set<ThumbnailKey> queued;
        m_queue.clear();
        for (const ThumbnailKey key : keys) {
            if (!m_inFlight.contains(key) && queued.insert(key).second)
                m_queue.push_back(key);
        }
    }
    m_wake.notify_all();
}

std::vector<std::pair<ThumbnailKey, ThumbnailLoader::Decoded>> ThumbnailLoader::takeReady()
{
    std::scoped_lock lock(m_mutex);
    return std::exchange(m_ready, {});
}

quint64 ThumbnailLoader::decodedCount() const
{
    return m_decoded.load(std::memory_order_relaxed);
}

void ThumbnailLoader::work(const std::stop_token &stop)
{
    while (true) {
        ThumbnailKey key = 0;
        {
            std::unique_lock lock(m_mutex);
            m_wake.wait(lock, stop, [this] { return !m_queue.empty(); });
            if (stop.stop_requested())
                return;
            key = m_queue.front();
            m_queue.pop_front();
            m_inFlight.insert(key);
        }

        const auto meanwhile = [&](Decoded decoded) { hand(key, std::move(decoded), false); };
        Decoded decoded = m_decoder(thumbnailAsset(key), thumbnailSize(key), meanwhile);
        // Before it is handed on, so that whoever takes it finds it counted.
        m_decoded.fetch_add(1, std::memory_order_relaxed);
        hand(key, std::move(decoded), true);
    }
}

void ThumbnailLoader::hand(ThumbnailKey key, Decoded decoded, bool isLast)
{
    if (!decoded.image.isNull())
        decoded.image.convertTo(QImage::Format_RGBX8888);
    bool wasEmpty = false;
    {
        std::scoped_lock lock(m_mutex);
        if (isLast)
            m_inFlight.erase(key);
        wasEmpty = m_ready.empty();
        m_ready.emplace_back(key, std::move(decoded));
    }
    if (wasEmpty)
        emit ready();
}
