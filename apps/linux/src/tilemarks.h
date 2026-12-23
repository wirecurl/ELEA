#pragma once

#include <QImage>
#include <QRectF>

#include <vector>

// What the small white marks over a tile of the timeline tell about its photo.
struct TileMarks
{
    int stack = 0; // photos in the stack the tile stands for; 0 for a photo on its own
    bool shared = false;
    bool live = false;

    bool any() const { return stack > 0 || shared || live; }
};

struct MarkQuad
{
    QRectF target;
    QRectF source; // in the sheet, 0 to 1
};

// Tiles with a side shorter than this go without marks.
inline constexpr qreal kMarkedTile = 56;

// All marks as one image, so one texture draws them all.
QImage markSheet(qreal devicePixelRatio);

// Appends the marks of the tile: its stack and the shared library at the top right, motion at the bottom right, left
// of the `taken` width there. A stack that finds no room is left out.
void placeMarks(const QRectF &tile, const TileMarks &marks, qreal taken, std::vector<MarkQuad> &quads);

// How far the marks at the top reach in from the right edge of a tile this wide; 0 without any.
qreal topMarksWidth(qreal tileWidth, const TileMarks &marks);
