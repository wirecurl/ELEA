#pragma once

#include "photolibrary.h"

#include <algorithm>
#include <cmath>
#include <initializer_list>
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

// From `left` to `right` and from `top` to `bottom` in parts of a photo, with a map that is named by a letter.
struct Somebody
{
    char name;
    double left;
    double right;
    double top;
    double bottom;
};

inline rust::Box<elea::bridge::FoundPersons> foundPersons(std::initializer_list<Somebody> all)
{
    constexpr int kAcross = 60;
    constexpr int kDown = 40;
    auto persons = elea::bridge::new_found_persons();
    for (const auto &[name, left, right, top, bottom] : all) {
        rust::Vec<std::uint8_t> cells;
        cells.reserve(size_t(kAcross) * kDown);
        for (int y = 0; y < kDown; ++y) {
            for (int x = 0; x < kAcross; ++x) {
                const double across = (x + 0.5) / kAcross;
                const double down = (y + 0.5) / kDown;
                cells.push_back(across > left && across < right && down > top && down < bottom ? 255 : 0);
            }
        }
        persons->add(std::string(64, name), {left, top, right - left, bottom - top}, kAcross, kDown, std::move(cells));
    }
    return persons;
}

// The same with a map of all of them together, which is over the whole width of the photo.
inline rust::Box<elea::bridge::FoundPersons> foundEveryone(std::initializer_list<Somebody> all)
{
    auto persons = foundPersons(all);
    persons->add_everyone(std::string(64, 'e'), 1, 2, {0, 255});
    return persons;
}
