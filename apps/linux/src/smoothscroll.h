#pragma once

#include "scrollmotion.h"

#include <QElapsedTimer>
#include <QObject>
#include <QPointer>
#include <QQuickItem>
#include <QtQml/qqmlregistration.h>

// Gives a Flickable the scrolling of the timeline for wheels and touchpads, so every view in the
// app moves alike. Dragging and flicking stay with the Flickable.
class SmoothScroll : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QQuickItem *flickable READ flickable WRITE setFlickable NOTIFY flickableChanged)

public:
    explicit SmoothScroll(QObject *parent = nullptr);

    QQuickItem *flickable() const;
    void setFlickable(QQuickItem *flickable);
    bool eventFilter(QObject *watched, QEvent *event) override;

signals:
    void flickableChanged();

private:
    struct Range {
        qreal start;
        qreal length;
    };

    Range range() const;
    void setPosition(qreal position);
    void watchWindow();
    void tick();

    QPointer<QQuickItem> m_flickable;
    QMetaObject::Connection m_windowConnection;
    QMetaObject::Connection m_tickConnection;
    ScrollMotion m_motion;
    QElapsedTimer m_clock;
    qint64 m_lastTickNs = -1;
    // Where this last put the content; anything else moving it ends the motion.
    qreal m_contentY = 0;
};
