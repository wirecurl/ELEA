#pragma once

#include <QObject>
#include <QTimer>

#include <chrono>

// Watches from start() to stop() whether anybody uses the app. Goes by the time of day, as the clock behind timers
// stands still while the computer sleeps.
class IdleWatch : public QObject
{
    Q_OBJECT

public:
    // Over once nobody was there for `limit`; touched() comes at most every `every`.
    IdleWatch(std::chrono::milliseconds limit, std::chrono::milliseconds every, QObject *parent = nullptr);

    void start();
    void stop();
    // Somebody is there, though they need not move anything, as while a video plays.
    void touch();

    bool eventFilter(QObject *watched, QEvent *event) override;

signals:
    void touched();
    void over();

private:
    bool endWhenOver();

    std::chrono::milliseconds m_limit;
    std::chrono::milliseconds m_every;
    QTimer m_check;
    qint64 m_last = 0;
    qint64 m_told = 0;
};
