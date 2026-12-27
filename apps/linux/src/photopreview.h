#pragma once

#include "photoeditor.h"

#include <QQuickItem>
#include <QtQml/qqmlregistration.h>

// The whole photo of an editor in its light and colour as they are now, neither turned nor cropped. The graphics card
// looks up each pixel of the photo, so it belongs into a layer of `pixels`, which then is put in place. Without a
// graphics card the workers draw it.
class PhotoPreview : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoEditor *editor READ editor WRITE setEditor NOTIFY editorChanged)
    // Whether there is something to show.
    Q_PROPERTY(bool ready READ isReady NOTIFY developed)
    // Of the picture it is drawn from.
    Q_PROPERTY(QSize pixels READ pixels NOTIFY developed)
    // Whether it is shown without its light and colour, but with its spots.
    Q_PROPERTY(bool uncoloured READ isUncoloured WRITE setUncoloured NOTIFY uncolouredChanged)

public:
    explicit PhotoPreview(QQuickItem *parent = nullptr);

    PhotoEditor *editor() const;
    void setEditor(PhotoEditor *editor);
    bool isReady() const;
    QSize pixels() const;
    bool isUncoloured() const;
    void setUncoloured(bool uncoloured);

signals:
    void editorChanged();
    void developed();
    void uncolouredChanged();

protected:
    QSGNode *updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *data) override;
    void itemChange(ItemChange change, const ItemChangeData &value) override;

private:
    void findOutWhatDraws();

    QPointer<PhotoEditor> m_editor;
    QMetaObject::Connection m_started;
    bool m_uncoloured = false;
};
