#include "stylepicture.h"

#include <QBrush>
#include <QPainter>
#include <QTransform>

StylePicture::StylePicture(QQuickItem *parent)
    : QQuickPaintedItem(parent)
{
    setAntialiasing(true);
}

QImage StylePicture::image() const
{
    return m_image;
}

void StylePicture::setImage(const QImage &image)
{
    if (m_image.cacheKey() == image.cacheKey())
        return;
    m_image = image;
    emit imageChanged();
    update();
}

qreal StylePicture::radius() const
{
    return m_radius;
}

void StylePicture::setRadius(qreal radius)
{
    if (m_radius == radius)
        return;
    m_radius = radius;
    emit radiusChanged();
    update();
}

void StylePicture::paint(QPainter *painter)
{
    if (m_image.isNull())
        return;
    QBrush brush(m_image);
    brush.setTransform(QTransform::fromScale(width() / m_image.width(), height() / m_image.height()));
    painter->setRenderHint(QPainter::SmoothPixmapTransform);
    painter->setPen(Qt::NoPen);
    painter->setBrush(brush);
    painter->drawRoundedRect(boundingRect(), m_radius, m_radius);
}
