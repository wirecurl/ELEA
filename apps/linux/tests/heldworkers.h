#pragma once

#include "photolibrary.h"

#include <QSemaphore>
#include <QThreadPool>

#include <memory>

// Keeps what is asked of a library waiting for as long as it lives, so a test sees the time before the answer.
class HeldWorkers
{
public:
    explicit HeldWorkers(PhotoLibrary &library)
    {
        // The library has a single worker.
        library.workers().start([held = m_held] { held->acquire(); });
    }
    ~HeldWorkers() { m_held->release(); }
    Q_DISABLE_COPY_MOVE(HeldWorkers)

private:
    std::shared_ptr<QSemaphore> m_held = std::make_shared<QSemaphore>();
};
