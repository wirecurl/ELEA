#pragma once

#include "rust/cxx.h"

#include <cstdint>

namespace elea::bridge {

enum class EventKind : std::uint32_t;
enum class ErrorKind : std::uint32_t;

// Receives library events on a library thread until the library is dropped; implementations hand them to the UI
// thread.
class EventSink
{
public:
    virtual ~EventSink() = default;
    // count is meaningful only for LeftOut, album only for AlbumRead.
    virtual void deliver(EventKind kind, ErrorKind error, rust::Str message, std::uint32_t count,
                         rust::Str album) const = 0;
};

} // namespace elea::bridge
