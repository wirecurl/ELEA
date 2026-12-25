#pragma once

#include "photoeditor.h"

#include <QImage>
#include <QPointer>
#include <QQuickItem>
#include <QtQml/qqmlregistration.h>

#include <array>

// The vignette of an editor, over what its crop leaves of the photo.
class VignetteLayer : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoEditor *editor READ editor WRITE setEditor NOTIFY editorChanged)

public:
    explicit VignetteLayer(QQuickItem *parent = nullptr);

    PhotoEditor *editor() const;
    void setEditor(PhotoEditor *editor);

signals:
    void editorChanged();

protected:
    QSGNode *updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *data) override;
    void geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry) override;

private:
    struct Shape
    {
        std::array<double, 4> amounts{};
        QSize size;

        bool operator==(const Shape &) const = default;
    };

    void draw();

    QPointer<PhotoEditor> m_editor;
    Shape m_shape;
    // Null without a vignette.
    QImage m_veil;
};
