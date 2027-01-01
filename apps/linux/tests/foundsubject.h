#pragma once

#include "photolibrary.h"

#include <algorithm>
#include <cmath>
#include <string>

// A round subject in the middle of the left of a photo, with an edge that is soft on one side. Its map is named by a letter.
inline rust::Box<elea::bridge::FoundSubject> foundSubject(char name = 'a')
{
    constexpr int kAcross = 64;
    constexpr int kDown = 40;
    rust::Vec<std::uint8_t> cells;
    cells.reserve(size_t(kAcross) * kDown);
    for (int y = 0; y < kDown; ++y) {
        for (int x = 0; x < kAcross; ++x) {
            const double away = std::hypot(x - 22, y - 20) - 13;
            const double soft = x < 22 ? 0.5 : 6;
            cells.push_back(std::uint8_t(std::lround(255 * std::clamp(0.5 - away / soft, 0.0, 1.0))));
        }
    }
    return elea::bridge::new_found_subject(std::string(64, name), elea::bridge::SubjectKind::Subject, kAcross, kDown,
                                           std::move(cells));
}

// A sky over the upper part of a photo, lower to the left and with a soft edge.
inline rust::Box<elea::bridge::FoundSubject> foundSky()
{
    constexpr int kAcross = 64;
    constexpr int kDown = 40;
    rust::Vec<std::uint8_t> cells;
    cells.reserve(size_t(kAcross) * kDown);
    for (int y = 0; y < kDown; ++y) {
        for (int x = 0; x < kAcross; ++x)
            cells.push_back(std::uint8_t(std::lround(255 * std::clamp((26 - x / 4.0 - y) / 3, 0.0, 1.0))));
    }
    return elea::bridge::new_found_subject(std::string(64, 'b'), elea::bridge::SubjectKind::Sky, kAcross, kDown,
                                           std::move(cells));
}
