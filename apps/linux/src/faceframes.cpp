#include "faceframes.h"

#include <algorithm>
#include <array>
#include <vector>

using namespace Qt::StringLiterals;

namespace {

// The room between a frame and its tag.
constexpr double kGap = 6;
// A tag that would cover more than this share of itself with other faces is left out.
constexpr double kTolerated = 0.12;
// A tag that would cover more than this share of its own face is left out, as on the small faces of a crowd.
constexpr double kCovered = 0.3;
// What it costs a tag to cover a part of its own face, as a share of covering another.
constexpr double kOwn = 0.25;
// What each step down the order of preferred places costs, as a share of the tag.
constexpr double kPreference = 0.01;

// The shortest side of a frame, in parts of the photo; the server takes no smaller one.
constexpr double kMinSide = 0.005;
// The shortest side of a frame on the screen, so its corners can still be told apart.
constexpr double kMinPixels = 16;
// A frame put down by a click or a key; a head is higher than wide.
constexpr QSizeF kHead(88, 110);

double areaOf(const QSizeF &size)
{
    return size.width() * size.height();
}

double shared(const QRectF &one, const QRectF &other)
{
    return areaOf(one.intersected(other).size());
}

// Unlike std::clamp, the least wins where nothing fits.
double limit(double value, double least, double most)
{
    return std::min(std::max(value, least), std::max(most, least));
}

// The box moved into the bounds, at their start where it is larger.
QRectF pushedInto(const QRectF &box, const QRectF &bounds)
{
    return {std::max(bounds.left(), std::min(box.left(), bounds.right() - box.width())),
            std::max(bounds.top(), std::min(box.top(), bounds.bottom() - box.height())), box.width(), box.height()};
}

// The places for a tag, the preferred first: under the face, over it, beside it, and at the foot of its frame.
std::array<QRectF, 9> candidates(const QRectF &frame, const QSizeF &tag)
{
    const double centre = frame.center().x() - tag.width() / 2;
    const double under = frame.bottom() + kGap;
    const double over = frame.top() - kGap - tag.height();
    const double middle = frame.center().y() - tag.height() / 2;
    const double right = frame.right() - tag.width();
    const auto at = [&tag](double left, double top) { return QRectF({left, top}, tag); };
    return {at(centre, under),
            at(centre, over),
            at(frame.left(), under),
            at(right, under),
            at(frame.left(), over),
            at(right, over),
            at(frame.right() + kGap, middle),
            at(frame.left() - kGap - tag.width(), middle),
            at(centre, frame.bottom() - kGap - tag.height())};
}

// The shortest sides of a frame, in parts of the photo.
QSizeF least(const QRectF &photo)
{
    return {std::min(1.0, std::max(kMinSide, kMinPixels / photo.width())),
            std::min(1.0, std::max(kMinSide, kMinPixels / photo.height()))};
}

// The frame at least as large as it may be and moved into the photo.
QRectF fitted(const QRectF &place, const QRectF &photo)
{
    const QSizeF min = least(photo);
    const double width = limit(place.width(), min.width(), 1);
    const double height = limit(place.height(), min.height(), 1);
    return {limit(place.left(), 0, 1 - width), limit(place.top(), 0, 1 - height), width, height};
}

// The point in parts of the photo, at its edge when it is beside it.
QPointF spot(const QPointF &point, const QRectF &photo)
{
    return {limit((point.x() - photo.left()) / photo.width(), 0, 1),
            limit((point.y() - photo.top()) / photo.height(), 0, 1)};
}

QPointF inParts(const QPointF &pixels, const QRectF &photo)
{
    return {pixels.x() / photo.width(), pixels.y() / photo.height()};
}

struct Tagged
{
    QString id;
    QRectF frame;
    QSizeF tag;
    int rank;
};

} // namespace

QRectF FaceFrames::onPhoto(const QRectF &place, const QRectF &photo)
{
    return {photo.left() + place.left() * photo.width(), photo.top() + place.top() * photo.height(),
            place.width() * photo.width(), place.height() * photo.height()};
}

QRectF FaceFrames::within(const QRectF &box, const QRectF &bounds)
{
    return box.intersected(bounds);
}

QRectF FaceFrames::tagBeside(const QRectF &frame, const QSizeF &tag, const QRectF &bounds)
{
    const auto places = candidates(frame, tag);
    const bool isOver = places[0].bottom() > bounds.bottom() && places[1].top() >= bounds.top();
    return pushedInto(places[isOver ? 1 : 0], bounds);
}

QVariantMap FaceFrames::placeTags(const QVariantList &faces, const QRectF &bounds)
{
    std::vector<Tagged> order;
    for (const QVariant &face : faces) {
        const QVariantMap map = face.toMap();
        order.push_back({map[u"id"_s].toString(), map[u"frame"_s].toRectF(), map[u"tag"_s].toSizeF(), map[u"rank"_s].toInt()});
    }
    std::ranges::stable_sort(order, [](const Tagged &one, const Tagged &other) {
        return one.rank != other.rank ? one.rank < other.rank : areaOf(one.frame.size()) > areaOf(other.frame.size());
    });
    std::vector<QRectF> taken;
    QVariantMap placed;
    for (const Tagged &face : order) {
        const double area = areaOf(face.tag);
        if (area <= 0 || face.tag.width() > bounds.width() || face.tag.height() > bounds.height())
            continue;
        std::optional<QRectF> best;
        double least = 0;
        double preference = 0;
        for (const QRectF &candidate : candidates(face.frame, face.tag)) {
            const QRectF box = pushedInto(candidate, bounds);
            const double step = kPreference * area * preference++;
            if (std::ranges::any_of(taken, [&box](const QRectF &other) { return shared(box, other) > 0; }))
                continue;
            double others = 0;
            for (const Tagged &other : order) {
                if (other.id != face.id)
                    others += shared(box, other.frame);
            }
            const double own = shared(box, face.frame);
            if (others > area * kTolerated || own > areaOf(face.frame.size()) * kCovered)
                continue;
            const double cost = others + own * kOwn + step;
            if (!best || cost < least) {
                best = box;
                least = cost;
            }
        }
        if (best) {
            taken.push_back(*best);
            placed.insert(face.id, *best);
        }
    }
    return placed;
}

QRectF FaceFrames::frameAt(const QPointF &point, const QRectF &photo)
{
    const double scale = std::min({1.0, photo.width() / 3 / kHead.width(), photo.height() / 3 / kHead.height()});
    const QSizeF size(kHead.width() * scale / photo.width(), kHead.height() * scale / photo.height());
    const QPointF middle = spot(point, photo);
    return fitted({middle.x() - size.width() / 2, middle.y() - size.height() / 2, size.width(), size.height()}, photo);
}

QRectF FaceFrames::frameInMiddle(const QRectF &photo, const QRectF &bounds)
{
    const QRectF shown = photo.intersected(bounds);
    return frameAt((shown.isEmpty() ? photo : shown).center(), photo);
}

QRectF FaceFrames::frameBetween(const QPointF &from, const QPointF &to, const QRectF &photo)
{
    return fitted(QRectF(spot(from, photo), spot(to, photo)).normalized(), photo);
}

QRectF FaceFrames::moved(const QRectF &place, const QPointF &by, const QRectF &photo)
{
    return fitted(place.translated(inParts(by, photo)), photo);
}

QRectF FaceFrames::resized(const QRectF &place, Qt::Corner corner, const QPointF &by, const QRectF &photo)
{
    const QSizeF min = least(photo);
    const QPointF to = inParts(by, photo);
    QRectF next = place;
    if (corner == Qt::TopLeftCorner || corner == Qt::BottomLeftCorner)
        next.setLeft(limit(place.left() + to.x(), 0, place.right() - min.width()));
    else
        next.setRight(limit(place.right() + to.x(), place.left() + min.width(), 1));
    if (corner == Qt::TopLeftCorner || corner == Qt::TopRightCorner)
        next.setTop(limit(place.top() + to.y(), 0, place.bottom() - min.height()));
    else
        next.setBottom(limit(place.bottom() + to.y(), place.top() + min.height(), 1));
    return fitted(next, photo);
}

QRectF FaceFrames::grown(const QRectF &place, const QPointF &by, const QRectF &photo)
{
    const QPointF half = inParts(by, photo) / 2;
    return fitted(place.adjusted(-half.x(), -half.y(), half.x(), half.y()), photo);
}
