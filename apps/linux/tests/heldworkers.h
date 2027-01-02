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
        : HeldWorkers(library.workers())
    {
    }
    explicit HeldWorkers(QThreadPool &workers)
    {
        for (; m_count < workers.maxThreadCount(); ++m_count)
            workers.start([held = m_held] { held->acquire(); });
    }
    ~HeldWorkers() { m_held->release(m_count); }
    Q_DISABLE_COPY_MOVE(HeldWorkers)

private:
    int m_count = 0;
    std::shared_ptr<QSemaphore> m_held = std::make_shared<QSemaphore>();
};
