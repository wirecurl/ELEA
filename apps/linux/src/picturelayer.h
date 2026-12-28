#pragma once

#include "fullpicture.h"

#include <QPointer>
#include <QQuickItem>
#include <QRectF>
#include <QtQml/qqmlregistration.h>

// A photo in full size over all of the item. The graphics card gets it in tiles: only those that are in view, those in
// the middle first and few with each frame, so that no frame waits for them.
class PictureLayer : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(FullPicture *picture READ picture WRITE setPicture NOTIFY pictureChanged)
    // What of the item is in view.
    Q_PROPERTY(QRectF seen READ seen WRITE setSeen NOTIFY seenChanged)

public:
    explicit PictureLayer(QQuickItem *parent = nullptr);

    FullPicture *picture() const;
    void setPicture(FullPicture *picture);
    QRectF seen() const;
    void setSeen(const QRectF &seen);

signals:
    void pictureChanged();
    void seenChanged();

protected:
    QSGNode *updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *data) override;

private:
    QPointer<FullPicture> m_picture;
    QRectF m_seen;
};
