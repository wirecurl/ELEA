#pragma once

#include "rust/cxx.h"

namespace elea::bridge {

// Shows the page of a sign-in through the browser. Called on the thread that signs in, so implementations hand the
// address to the UI thread.
class BrowserOpener
{
public:
    virtual ~BrowserOpener() = default;
    virtual void open(rust::Str url) const = 0;
};

} // namespace elea::bridge
