#pragma once

#include "photolibrary.h"

#include <QDateTime>

// What the library tells of files of guests.
struct GuestSample
{
    elea::bridge::GuestFileState state = elea::bridge::GuestFileState::Ready;
    std::uint64_t durationMs = 0;
    elea::bridge::GuestDuplicate duplicate = elea::bridge::GuestDuplicate::None;
    // Until the server deletes it.
    qint64 seconds = 30 * 24 * 60 * 60;
};

struct GuestSampleBatch
{
    const char *guest;
    const char *album; // null when it is gone
    const char *link;
    QList<GuestSample> files;
};

inline constexpr qint64 kFirstGuestKey = 7'000'000;

// The files have the keys from kFirstGuestKey on, and ids like "file-0".
inline elea::bridge::GuestList guestList(const QList<GuestSampleBatch> &batches)
{
    elea::bridge::GuestList list{{}, {}, true, true};
    const qint64 now = QDateTime::currentSecsSinceEpoch();
    for (const GuestSampleBatch &batch : batches) {
        for (const GuestSample &file : batch.files) {
            const auto index = list.files.size();
            list.files.push_back({kFirstGuestKey + qint64(index), "file-" + std::to_string(index), list.batches.size(),
                                  file.state, file.durationMs > 0, file.durationMs, now + file.seconds, file.duplicate});
        }
        list.batches.push_back({"batch-" + std::to_string(list.batches.size()), batch.guest,
                                now - qint64(list.batches.size()) * 3600, batch.album != nullptr,
                                batch.album != nullptr ? batch.album : "", batch.link});
    }
    return list;
}
