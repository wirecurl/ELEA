#include "scrollmotion.h"

#include <algorithm>
#include <cmath>

namespace {

constexpr qreal kFriction = 3.2;            // coasting speed decay per second (exponential)
constexpr qreal kGlideRate = 20;            // share of the remaining glide covered per second (exponential)
constexpr qreal kSlowest = 12;              // pixels per second below which coasting stops
constexpr qreal kFlickSpeed = 60;           // pixels per second a touchpad must leave with to coast
constexpr qint64 kSampleWindowNs = 100'000'000;

} // namespace

qreal ScrollMotion::wheel(const QWheelEvent &event, qreal position, qreal maximum, qreal viewHeight, qint64 nowNs)
{
    // Touchpads report gesture phases; wheels don't, even high-resolution ones that also send pixels.
    const bool touchpad = event.phase() != Qt::NoScrollPhase;
    const qreal pixels = event.pixelDelta().isNull() ? event.angleDelta().y() / 8.0 : event.pixelDelta().y();

    if (!touchpad) {
        m_coasting = false;
        const qreal notches = event.angleDelta().isNull() ? pixels / 15.0 : event.angleDelta().y() / 120.0;
        // Same distance per notch as GTK: the visible height to the power of two thirds.
        glide(-notches * std::pow(viewHeight, 2.0 / 3.0), position, maximum);
        return position;
    }

    m_gliding = false;
    if (event.phase() == Qt::ScrollBegin)
        m_samples.clear();
    if (pixels != 0) {
        m_coasting = false;
        m_samples.emplace_back(nowNs, -pixels);
        position = std::clamp<qreal>(position - pixels, 0, maximum);
    }
    while (!m_samples.empty() && nowNs - m_samples.front().first > kSampleWindowNs)
        m_samples.pop_front();
    if (event.phase() == Qt::ScrollEnd) {
        qreal distance = 0;
        for (const auto &[time, delta] : m_samples)
            distance += delta;
        const qreal span = m_samples.size() >= 2 ? (nowNs - m_samples.front().first) / 1e9 : 0;
        m_velocity = span > 0.016 ? distance / span : 0;
        m_coasting = std::abs(m_velocity) > kFlickSpeed;
        m_samples.clear();
    }
    return position;
}

void ScrollMotion::glide(qreal delta, qreal position, qreal maximum)
{
    if (!m_gliding)
        m_target = position;
    m_target = std::clamp<qreal>(m_target + delta, 0, maximum);
    m_gliding = true;
    m_coasting = false;
}

void ScrollMotion::fling(qreal velocity)
{
    m_gliding = false;
    m_velocity = velocity;
    m_coasting = true;
}

qreal ScrollMotion::advance(qreal position, qreal maximum, qreal seconds)
{
    if (m_gliding) {
        const qreal target = std::clamp<qreal>(m_target, 0, maximum);
        const qreal remaining = target - position;
        if (std::abs(remaining) < 0.5) {
            m_gliding = false;
            return target;
        }
        return position + remaining * (1 - std::exp(-seconds * kGlideRate));
    }
    if (m_coasting) {
        position = std::clamp<qreal>(position + m_velocity * seconds, 0, maximum);
        m_velocity *= std::exp(-seconds * kFriction);
        if (std::abs(m_velocity) < kSlowest || position <= 0 || position >= maximum)
            m_coasting = false;
    }
    return position;
}

void ScrollMotion::stop()
{
    m_gliding = false;
    m_coasting = false;
    m_velocity = 0;
}

bool ScrollMotion::active() const
{
    return m_gliding || m_coasting;
}
