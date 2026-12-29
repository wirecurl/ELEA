#include "comparedview.h"

#include <algorithm>
#include <cmath>

ComparedView ComparedView::within(QSizeF pane, qreal aspect) const
{
    const qreal shown = std::clamp(std::isfinite(scale) ? scale : 1.0, 1.0, kMostScale);
    const QSizeF size = fitted(pane, aspect) * shown;
    const auto kept = [](qreal middle, qreal photo, qreal room) {
        if (photo <= room || photo == 0)
            return 0.5;
        const qreal half = room / photo / 2;
        return std::clamp(std::isfinite(middle) ? middle : 0.5, half, 1 - half);
    };
    return {shown, {kept(centre.x(), size.width(), pane.width()), kept(centre.y(), size.height(), pane.height())}};
}

ComparedView ComparedView::zoomed(QSizeF pane, qreal aspect, qreal factor, QPointF at) const
{
    const QSizeF size = fitted(pane, aspect);
    if (size.isEmpty() || !(factor > 0))
        return *this;
    const qreal next = std::clamp(scale * factor, 1.0, kMostScale);
    const QPointF off = at - QPointF(pane.width(), pane.height()) / 2;
    const auto there = [&](qreal zoom) {
        return QPointF(off.x() / (size.width() * zoom), off.y() / (size.height() * zoom));
    };
    return ComparedView{next, centre + there(scale) - there(next)}.within(pane, aspect);
}

ComparedView ComparedView::moved(QSizeF pane, qreal aspect, QPointF by) const
{
    const QSizeF size = fitted(pane, aspect) * scale;
    if (size.isEmpty())
        return *this;
    return ComparedView{scale, centre - QPointF(by.x() / size.width(), by.y() / size.height())}.within(pane, aspect);
}

QRectF ComparedView::placed(QSizeF pane, qreal aspect) const
{
    const ComparedView view = within(pane, aspect);
    const QSizeF size = fitted(pane, aspect) * view.scale;
    return {{pane.width() / 2 - view.centre.x() * size.width(), pane.height() / 2 - view.centre.y() * size.height()},
            size};
}

Arrangement Arrangement::of(QSizeF room, const QList<qreal> &aspects, qreal gap)
{
    const int count = std::max(1, int(aspects.size()));
    const auto side = [gap](qreal room, int parts) {
        return std::max(0.0, std::floor((room - gap * (parts - 1)) / parts));
    };
    Arrangement best;
    qreal most = -1;
    for (int columns = 1; columns <= count; ++columns) {
        const int rows = (count + columns - 1) / columns;
        const QSizeF pane(side(room.width(), columns), side(room.height(), rows));
        qreal area = 0;
        for (const qreal aspect : aspects) {
            const QSizeF size = fitted(pane, aspect);
            area += size.width() * size.height();
        }
        if (area > most) {
            most = area;
            best = {columns, pane};
        }
    }
    return best;
}

QSizeF fitted(QSizeF pane, qreal aspect)
{
    if (pane.isEmpty() || !(aspect > 0))
        return {0, 0};
    return pane.width() / pane.height() > aspect ? QSizeF(pane.height() * aspect, pane.height())
                                                 : QSizeF(pane.width(), pane.width() / aspect);
}
