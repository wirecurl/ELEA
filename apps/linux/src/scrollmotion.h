#pragma once

#include <QWheelEvent>

#include <deque>
#include <utility>

// How every scrolled view in the app moves: a touchpad moves it with the fingers and lets it coast
// on with their speed; a wheel notch or a key glides it to where it points. Positions run from 0
// to a maximum the view gives with each call.
class ScrollMotion
{
public:
    // Returns where the view is at once; wheels and coasting continue in advance().
    qreal wheel(const QWheelEvent &event, qreal position, qreal maximum, qreal viewHeight, qint64 nowNs);
    // Glides by `delta` beyond where a running glide is heading.
    void glide(qreal delta, qreal position, qreal maximum);
    void fling(qreal velocity);
    // Moves on by `seconds` and returns the new position.
    qreal advance(qreal position, qreal maximum, qreal seconds);
    void stop();
    bool active() const;

private:
    bool m_gliding = false;
    qreal m_target = 0;
    bool m_coasting = false;
    qreal m_velocity = 0;
    std::deque<std::pair<qint64, qreal>> m_samples; // touchpad deltas of the last 100 ms
};
