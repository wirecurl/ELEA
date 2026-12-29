#pragma once

#include <QList>
#include <QPointF>
#include <QRectF>
#include <QSizeF>

// The part of a photo that is seen, by the photo and not by where it shows, so that photos of other sizes and shapes
// show the same spot. The web app has the same rules, tested by the same cases.
struct ComparedView
{
    static constexpr qreal kMostScale = 32;

    // How many times larger than it fits its pane.
    qreal scale = 1;
    // What of the photo is in the middle, 0 to 1 across and down.
    QPointF centre{0.5, 0.5};

    bool operator==(const ComparedView &) const = default;

    // With the edges of the photo outside the pane where it is larger. An aspect is width divided by height.
    ComparedView within(QSizeF pane, qreal aspect) const;
    // Around a point of the pane, which keeps its spot of the photo.
    ComparedView zoomed(QSizeF pane, qreal aspect, qreal factor, QPointF at) const;
    ComparedView moved(QSizeF pane, qreal aspect, QPointF by) const;
    // Where the photo is in the pane.
    QRectF placed(QSizeF pane, qreal aspect) const;
};

// Panes of one size.
struct Arrangement
{
    int columns = 1;
    QSizeF pane;

    // As many in a row as show photos of these aspects largest in the room.
    static Arrangement of(QSizeF room, const QList<qreal> &aspects, qreal gap);
};

// The size of a photo that fits a pane.
QSizeF fitted(QSizeF pane, qreal aspect);
