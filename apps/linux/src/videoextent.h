#pragma once

#include "elea-bridge/src/lib.rs.h"

#include <QObject>
#include <QString>
#include <QtQml/qqmlregistration.h>

// What a player gets of a video, and what of that it is to show. All times are in milliseconds.
class VideoExtent
{
    Q_GADGET
    QML_VALUE_TYPE(videoExtent)
    // Where in the whole video that of the player begins.
    Q_PROPERTY(qint64 offset READ offset FINAL)
    // From where to where the player has to keep to it itself, on its own clock; an end of -1 is that of what it gets.
    Q_PROPERTY(qint64 begins READ begins FINAL)
    Q_PROPERTY(qint64 ends READ ends FINAL)

public:
    VideoExtent() = default;
    explicit VideoExtent(const elea::bridge::VideoExtent &extent);

    // All of a video on a server that trims them, whatever it shows.
    static VideoExtent whole();

    qint64 offset() const { return m_made.isEmpty() ? 0 : m_start; }
    qint64 begins() const { return m_made.isEmpty() ? m_start : 0; }
    qint64 ends() const { return m_made.isEmpty() && m_end > 0 ? m_end : -1; }
    elea::bridge::VideoExtent toBridge() const;

    friend bool operator==(const VideoExtent &, const VideoExtent &) = default;

private:
    // The part in the whole video; an end of 0 stands for everything the server gives.
    qint64 m_start = 0;
    qint64 m_end = 0;
    // Names the video of the part alone; empty without one.
    QString m_made;
    bool m_isWhole = false;
};
