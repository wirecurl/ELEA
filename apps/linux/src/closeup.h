#pragma once

#include "fullpicture.h"
#include "photoeditor.h"

#include <QImage>
#include <QPointF>
#include <QPointer>
#include <QQuickItem>
#include <QRect>
#include <QRectF>
#include <QtQml/qqmlregistration.h>

#include <memory>
#include <optional>

// A part of the photo of an editor in full size with its spots, noise reduction, sharpness, light and colour as they are
// now. The workers draw it. It is as large as the photo has pixels, of which only the part is painted: whoever shows it
// puts it in place with the way the photo lies.
class CloseUp : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoEditor *editor READ editor WRITE setEditor NOTIFY editorChanged)
    // The photo of the editor without its edit.
    Q_PROPERTY(FullPicture *picture READ picture WRITE setPicture NOTIFY pictureChanged)
    // How many pixels of the frame it shows across and down, unless the crop has fewer.
    Q_PROPERTY(int side READ side WRITE setSide NOTIFY sideChanged)
    // What it shows, in the frame of the editor and on whole pixels of that. Until somebody chose a place it is where
    // noise and sharpness are seen best.
    Q_PROPERTY(QRectF shown READ shown NOTIFY shownChanged)
    // Shows the photo with its spots alone.
    Q_PROPERTY(bool plain READ isPlain WRITE setPlain NOTIFY plainChanged)
    // Whether there is something to show.
    Q_PROPERTY(bool ready READ isReady NOTIFY drawn)
    // Whether the full size that came is of another size than the photo.
    Q_PROPERTY(bool foreign READ isForeign NOTIFY pictureChanged)

public:
    explicit CloseUp(QQuickItem *parent = nullptr);
    ~CloseUp() override;

    PhotoEditor *editor() const;
    void setEditor(PhotoEditor *editor);
    FullPicture *picture() const;
    void setPicture(FullPicture *picture);
    int side() const;
    void setSide(int side);
    QRectF shown() const;
    bool isPlain() const;
    void setPlain(bool plain);
    bool isReady() const;
    bool isForeign() const;
    // What is painted, and where it is in the photo.
    QImage image() const;
    QRect part() const;

    // Chooses what is around a point of the frame.
    Q_INVOKABLE void put(QPointF point);
    // Moves what it shows by quarters of it.
    Q_INVOKABLE void move(int right, int down);

signals:
    void editorChanged();
    void pictureChanged();
    void sideChanged();
    void shownChanged();
    void plainChanged();
    void drawn();

protected:
    QSGNode *updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *data) override;
    void itemChange(ItemChange change, const ItemChangeData &value) override;

private:
    using Light = std::shared_ptr<const rust::Box<elea::bridge::Light>>;
    using Excerpt = std::shared_ptr<const rust::Box<elea::bridge::Excerpt>>;

    // What a picture is made of.
    struct Order
    {
        QImage full;
        QRect part;
        Light light;
        std::shared_ptr<const DevelopedPhoto> photo;
        bool plain = false;
    };

    void forget();
    void follow();
    void lay();
    // Looks for where noise and sharpness are seen best, if nobody chose a place that shows.
    void look();
    void draw();
    void take(const Order &order, const Excerpt &excerpt, const QImage &image);
    bool isDone(const Order &order) const;
    // Of the photo in its pixels, for what is shown of the frame.
    QRect partOf(QRectF shown) const;

    QPointer<PhotoEditor> m_editor;
    QPointer<FullPicture> m_picture;
    int m_side = 0;
    bool m_plain = false;
    // In parts of the sides of the photo.
    std::optional<QPointF> m_chosen;
    std::optional<QPointF> m_found;
    // For which crop it was found.
    QRectF m_lookedAt;
    QRectF m_shown;
    // Whether a worker is at something, and whether that is of the photo before.
    bool m_busy = false;
    bool m_looking = false;
    quint64 m_generation = 0;
    // What the image was made of, and what was cut out of the photo for it.
    std::optional<Order> m_order;
    Excerpt m_excerpt;
    QImage m_image;
    // What the node has.
    qint64 m_brought = 0;
};
