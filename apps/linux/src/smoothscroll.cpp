#include "smoothscroll.h"

#include <QQuickWindow>

#include <algorithm>
#include <cmath>


SmoothScroll::SmoothScroll(QObject *parent)
    : QObject(parent)
{
    m_clock.start();
}

QQuickItem *SmoothScroll::flickable() const
{
    return m_flickable;
}

void SmoothScroll::setFlickable(QQuickItem *flickable)
{
    if (m_flickable == flickable)
        return;
    if (m_flickable)
        m_flickable->removeEventFilter(this);
    disconnect(m_windowConnection);
    m_motion.stop();
    m_flickable = flickable;
    if (m_flickable) {
        m_flickable->installEventFilter(this);
        m_windowConnection = connect(m_flickable, &QQuickItem::windowChanged, this, &SmoothScroll::watchWindow);
    }
    watchWindow();
    emit flickableChanged();
}

SmoothScroll::Range SmoothScroll::range() const
{
    const auto number = [this](const char *name) { return m_flickable->property(name).toReal(); };
    const qreal start = number("originY") - number("topMargin");
    const qreal end = number("originY") + number("contentHeight") + number("bottomMargin") - m_flickable->height();
    return {start, std::max<qreal>(0, end - start)};
}

void SmoothScroll::setPosition(qreal position)
{
    m_contentY = range().start + position;
    m_flickable->setProperty("contentY", m_contentY);
}

void SmoothScroll::watchWindow()
{
    disconnect(m_tickConnection);
    if (m_flickable && m_flickable->window())
        m_tickConnection = connect(m_flickable->window(), &QQuickWindow::afterAnimating, this, &SmoothScroll::tick);
}

bool SmoothScroll::eventFilter(QObject *watched, QEvent *event)
{
    if (watched != m_flickable || event->type() != QEvent::Wheel)
        return QObject::eventFilter(watched, event);
    const auto *wheel = static_cast<QWheelEvent *>(event);
    // Horizontal and zooming wheels are someone else's.
    if (wheel->modifiers() & Qt::ControlModifier || (wheel->angleDelta().y() == 0 && wheel->pixelDelta().y() == 0))
        return false;
    const Range bounds = range();
    const qreal position = m_flickable->property("contentY").toReal() - bounds.start;
    setPosition(m_motion.wheel(*wheel, position, bounds.length, m_flickable->height(), m_clock.nsecsElapsed()));
    if (m_motion.active() && m_flickable->window())
        m_flickable->window()->update();
    return true;
}

void SmoothScroll::tick()
{
    if (!m_flickable || !m_motion.active()) {
        m_lastTickNs = -1;
        return;
    }
    const qreal contentY = m_flickable->property("contentY").toReal();
    if (std::abs(contentY - m_contentY) > 0.5 || m_flickable->property("dragging").toBool()) {
        m_motion.stop();
        m_lastTickNs = -1;
        return;
    }
    const qint64 now = m_clock.nsecsElapsed();
    const qreal seconds = m_lastTickNs < 0 ? 1.0 / 60 : std::clamp((now - m_lastTickNs) / 1e9, 0.0, 0.05);
    m_lastTickNs = now;
    const Range bounds = range();
    setPosition(m_motion.advance(contentY - bounds.start, bounds.length, seconds));
    if (m_motion.active())
        m_flickable->window()->update();
    else
        m_lastTickNs = -1;
}
