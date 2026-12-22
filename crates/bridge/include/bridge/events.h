#pragma once

#include "rust/cxx.h"

#include <cstdint>

namespace elea::bridge {

enum class EventKind : std::uint8_t;
enum class ErrorKind : std::uint8_t;

// Receives library events on a library thread until the library is dropped; implementations hand them to the UI
// thread.
class EventSink
{
public:
    virtual ~EventSink() = default;
    virtual void deliver(EventKind kind, ErrorKind error, rust::Str message) const = 0;
};

} // namespace elea::bridge
