#pragma once

#include "photolibrary.h"

#include <QPointer>
#include <QThreadPool>

#include <memory>
#include <utility>

// Asks the library on a worker. take(asker, answer) follows on the main thread, unless the asker is gone by then.
template <typename Asker, typename Ask, typename Take>
void askLibrary(PhotoLibrary *library, Asker *asker, Ask ask, Take take)
{
    const elea::bridge::Library *bridge = &library->bridge();
    library->workers().start([bridge, library, asker = QPointer<Asker>(asker), ask = std::move(ask), take = std::move(take)] {
        auto answer = std::make_shared<decltype(ask(*bridge))>(ask(*bridge));
        // The library outlives its workers; the asker may not.
        QMetaObject::invokeMethod(
            library, [asker, answer, take] {
                if (asker)
                    take(asker.data(), *answer);
            },
            Qt::QueuedConnection);
    });
}
