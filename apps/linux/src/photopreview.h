#pragma once

#include "photoeditor.h"

#include <QQuickItem>
#include <QtQml/qqmlregistration.h>

// The whole photo of an editor in its light and colour as they are now, neither turned nor cropped. The graphics card
// looks up each pixel of the photo, so it belongs into a layer of `pixels`, which then is scaled and turned. Without a
// graphics card the workers draw it.
class PhotoPreview : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoEditor *editor READ editor WRITE setEditor NOTIFY editorChanged)
    Q_PROPERTY(bool mirror READ isMirror WRITE setMirror NOTIFY mirrorChanged)
    // Whether there is something to show.
    Q_PROPERTY(bool ready READ isReady NOTIFY developed)
    // Of the picture it is drawn from.
    Q_PROPERTY(QSize pixels READ pixels NOTIFY developed)

public:
    explicit PhotoPreview(QQuickItem *parent = nullptr);

    PhotoEditor *editor() const;
    void setEditor(PhotoEditor *editor);
    bool isMirror() const;
    void setMirror(bool mirror);
    bool isReady() const;
    QSize pixels() const;

signals:
    void editorChanged();
    void mirrorChanged();
    void developed();

protected:
    QSGNode *updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *data) override;
    void itemChange(ItemChange change, const ItemChangeData &value) override;

private:
    void findOutWhatDraws();

    QPointer<PhotoEditor> m_editor;
    QMetaObject::Connection m_started;
    bool m_mirror = false;
};
