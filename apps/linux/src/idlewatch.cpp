#include "idlewatch.h"

#include <QCoreApplication>
#include <QDateTime>
#include <QEvent>

#include <algorithm>

using namespace std::chrono_literals;

IdleWatch::IdleWatch(std::chrono::milliseconds limit, std::chrono::milliseconds every, QObject *parent)
    : QObject(parent)
    , m_limit(limit)
    , m_every(every)
{
    m_check.setInterval(std::min<std::chrono::milliseconds>(1s, limit / 4));
    connect(&m_check, &QTimer::timeout, this, &IdleWatch::endWhenOver);
}

void IdleWatch::start()
{
    m_last = m_told = QDateTime::currentMSecsSinceEpoch();
    m_check.start();
    QCoreApplication::instance()->installEventFilter(this);
}

void IdleWatch::stop()
{
    m_check.stop();
    QCoreApplication::instance()->removeEventFilter(this);
}

void IdleWatch::touch()
{
    // The first touch after the computer has slept comes before the timer.
    if (!m_check.isActive() || endWhenOver())
        return;
    m_last = QDateTime::currentMSecsSinceEpoch();
    if (m_last - m_told < m_every.count())
        return;
    m_told = m_last;
    emit touched();
}

bool IdleWatch::eventFilter(QObject *watched, QEvent *event)
{
    switch (event->type()) {
    case QEvent::KeyPress:
    case QEvent::MouseButtonPress:
    case QEvent::MouseMove:
    case QEvent::Wheel:
    case QEvent::TouchBegin:
    case QEvent::TouchUpdate:
        touch();
        break;
    default:
        break;
    }
    return QObject::eventFilter(watched, event);
}

bool IdleWatch::endWhenOver()
{
    if (QDateTime::currentMSecsSinceEpoch() - m_last < m_limit.count())
        return false;
    stop();
    emit over();
    return true;
}
