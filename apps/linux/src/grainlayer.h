#pragma once

#include "photoeditor.h"

#include <QImage>
#include <QPointer>
#include <QQuickItem>
#include <QtQml/qqmlregistration.h>

#include <memory>

class GrainTexture;

// The grain of an editor over what its crop leaves of the photo, as large as that. How far it moves a pixel depends on
// what is there, so shaders/grain.frag lays it, which has the pattern from here as a texture. Without a graphics card
// the workers draw all that the crop leaves, and this shows it. Nothing is worked out while it is not visible.
class GrainLayer : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoEditor *editor READ editor WRITE setEditor NOTIFY editorChanged)
    // Whether the shader has something to lay, and how strongly, 0 to 1.
    Q_PROPERTY(bool shading READ isShading NOTIFY found)
    Q_PROPERTY(qreal amount READ amount NOTIFY amountChanged)
    // The pixels of the screen that this covers, as many whole ones, and those in the measure of an item. A pattern of
    // as many follows a moment later.
    Q_PROPERTY(QSizeF covered READ covered NOTIFY coveredChanged)
    Q_PROPERTY(QSize pixels READ pixels NOTIFY coveredChanged)
    Q_PROPERTY(QRectF grid READ grid NOTIFY coveredChanged)

public:
    using Pattern = std::shared_ptr<const rust::Box<elea::bridge::Grain>>;

    explicit GrainLayer(QQuickItem *parent = nullptr);
    ~GrainLayer() override;

    PhotoEditor *editor() const;
    void setEditor(PhotoEditor *editor);
    bool isShading() const;
    qreal amount() const;
    QSizeF covered() const;
    QSize pixels() const;
    QRectF grid() const;

    bool isTextureProvider() const override;
    QSGTextureProvider *textureProvider() const override;

signals:
    void editorChanged();
    void amountChanged();
    void coveredChanged();
    void found();

protected:
    QSGNode *updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *data) override;
    void geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry) override;
    void itemChange(ItemChange change, const ItemChangeData &value) override;
    void releaseResources() override;

private slots:
    // Called by the scene graph by its name.
    void invalidateSceneGraph();

private:
    // All that a pattern goes by.
    struct Shape
    {
        qreal size = 0;
        qreal roughness = 0;
        QSize pixels;

        bool operator==(const Shape &) const = default;
    };
    // What the crop leaves, and of which photo.
    struct Part
    {
        quint64 photo = 0;
        QRectF crop;
        qreal turned = 0;
        bool mirrored = false;

        bool operator==(const Part &) const = default;
    };

    void follow();
    void measure();
    void find();
    void take(const Shape &shape, const Pattern &pattern, const QImage &texels, const QImage &picture, const Part &part);
    Part part() const;
    bool showsPicture() const;

    QPointer<PhotoEditor> m_editor;
    qreal m_amount = 0;
    QSizeF m_covered;
    // Counts the photos of the editor.
    quint64 m_photo = 0;
    bool m_busy = false;
    // Whether something changed since the last search was begun.
    bool m_stale = false;
    Shape m_shape;
    Pattern m_pattern;
    // The pattern, for the shader.
    QImage m_texels;
    // What is shown without a graphics card, and what of.
    QImage m_picture;
    Part m_pictured;
    // Only touched by the scene graph while this waits for it.
    mutable std::unique_ptr<GrainTexture> m_texture;
    qint64 m_shown = 0;
};
