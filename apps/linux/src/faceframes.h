#pragma once

#include <QObject>
#include <QPointF>
#include <QRectF>
#include <QSizeF>
#include <QVariantMap>
#include <QtQml/qqmlregistration.h>

#include <optional>

// Where the frames around faces and the tags with their names go, and what a pointer or a key makes of a frame. A place
// is in parts of the photo, everything else in pixels of what shows it.
class FaceFrames : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

public:
    using QObject::QObject;

    // The place in the pixels the photo takes.
    Q_INVOKABLE static QRectF onPhoto(const QRectF &place, const QRectF &photo);
    // Empty when nothing of the box is within the bounds.
    Q_INVOKABLE static QRectF within(const QRectF &box, const QRectF &bounds);

    // Where the tag of a single face goes: under its frame, or over it at the foot of the bounds.
    Q_INVOKABLE static QRectF tagBeside(const QRectF &frame, const QSizeF &tag, const QRectF &bounds);
    // Where the tags of all go, by the id of the face: near the faces, never over one another and hardly over other
    // faces. Each is {id, frame, tag, rank}: its frame, the size of its tag, and whose turn it is where room is short,
    // the lowest first. A face whose tag finds no such place is missing, as in a crowd; its frame has to do.
    Q_INVOKABLE static QVariantMap placeTags(const QVariantList &faces, const QRectF &bounds);

    // A frame around the face at a point, as large as a head usually is on the screen, or smaller on a small photo.
    Q_INVOKABLE static QRectF frameAt(const QPointF &point, const QRectF &photo);
    // A frame in the middle of what the bounds show of the photo.
    Q_INVOKABLE static QRectF frameInMiddle(const QRectF &photo, const QRectF &bounds);
    // The frame drawn from one point to another.
    Q_INVOKABLE static QRectF frameBetween(const QPointF &from, const QPointF &to, const QRectF &photo);
    // The frame moved by so many pixels, within the photo.
    Q_INVOKABLE static QRectF moved(const QRectF &place, const QPointF &by, const QRectF &photo);
    // The frame with a corner moved by so many pixels; the opposite one stays.
    Q_INVOKABLE static QRectF resized(const QRectF &place, Qt::Corner corner, const QPointF &by, const QRectF &photo);
    // The frame grown or shrunk around its middle by so many pixels.
    Q_INVOKABLE static QRectF grown(const QRectF &place, const QPointF &by, const QRectF &photo);
};
