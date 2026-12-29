#pragma once

#include "fullpicture.h"
#include "tileuploads.h"

#include <QPointer>
#include <QQuickItem>
#include <QRectF>
#include <QtQml/qqmlregistration.h>

#include <memory>

// A photo in full size over all of the item. The graphics card gets it in tiles, as large as the screen can show them:
// only those that are in view, those in the middle first and few with each frame, so that no frame waits for them.
class PictureLayer : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(FullPicture *picture READ picture WRITE setPicture NOTIFY pictureChanged)
    // What of the item is in view.
    Q_PROPERTY(QRectF seen READ seen WRITE setSeen NOTIFY seenChanged)
    // How many bytes it may take on the graphics card. Where they are too few, it is less sharp.
    Q_PROPERTY(qint64 budget READ budget WRITE setBudget NOTIFY budgetChanged)

public:
    explicit PictureLayer(QQuickItem *parent = nullptr);

    FullPicture *picture() const;
    void setPicture(FullPicture *picture);
    QRectF seen() const;
    void setSeen(const QRectF &seen);
    qint64 budget() const;
    void setBudget(qint64 budget);

signals:
    void pictureChanged();
    void seenChanged();
    void budgetChanged();

protected:
    QSGNode *updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *data) override;
    void itemChange(ItemChange change, const ItemChangeData &value) override;

private:
    QPointer<FullPicture> m_picture;
    QRectF m_seen;
    qint64 m_budget = 256LL << 20;
    std::shared_ptr<TileUploads> m_uploads;
};
