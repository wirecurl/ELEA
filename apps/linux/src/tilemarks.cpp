#include "tilemarks.h"

#include <QFont>
#include <QGuiApplication>
#include <QImageReader>
#include <QPainter>

#include <array>
#include <cmath>
#include <string>

using namespace Qt::StringLiterals;

namespace {

constexpr qreal kInset = 6;
constexpr qreal kGap = 6;
constexpr qreal kIcon = 16;
constexpr qreal kDigit = 7;
constexpr qreal kDigitGap = 2; // between the icon of a stack and its size
// Room around each mark in the sheet for its shadow.
constexpr qreal kBleed = 3;

// The marks in the order the sheet holds them; the ten digits follow.
enum Sprite { Stack, Shared, Live, Zero };
constexpr int kSprites = Zero + 10;

constexpr qreal widthOf(int sprite)
{
    return sprite < Zero ? kIcon : kDigit;
}

constexpr qreal leftOf(int sprite)
{
    qreal left = 0;
    for (int before = 0; before < sprite; ++before)
        left += widthOf(before) + 2 * kBleed;
    return left;
}

constexpr QSizeF kSheet(leftOf(kSprites), kIcon + 2 * kBleed);

MarkQuad quad(int sprite, QPointF position)
{
    const QSizeF size(widthOf(sprite) + 2 * kBleed, kSheet.height());
    return {{position - QPointF(kBleed, kBleed), size},
            {leftOf(sprite) / kSheet.width(), 0, size.width() / kSheet.width(), 1}};
}

qreal stackWidth(int count)
{
    return kIcon + kDigitGap + kDigit * qreal(std::to_string(count).size());
}

bool showsStack(qreal tileWidth, const TileMarks &marks)
{
    const qreal shared = marks.shared ? kIcon + kGap : 0;
    return marks.stack > 0 && 2 * kInset + shared + stackWidth(marks.stack) <= tileWidth;
}

} // namespace

QImage markSheet(qreal devicePixelRatio)
{
    QImage marks((kSheet * devicePixelRatio).toSize(), QImage::Format_ARGB32_Premultiplied);
    marks.fill(Qt::transparent);
    marks.setDevicePixelRatio(devicePixelRatio);
    QImage sheet = marks;
    {
        QPainter painter(&marks);
        painter.setRenderHint(QPainter::Antialiasing);
        static constexpr std::array icons{"stack", "people", "live"};
        for (int sprite = Stack; sprite < Zero; ++sprite) {
            QImageReader reader(u":/qt/qml/Elea/icons/%1.svg"_s.arg(QLatin1StringView(icons[size_t(sprite)])));
            const int side = int(std::ceil(kIcon * devicePixelRatio));
            reader.setScaledSize({side, side});
            painter.drawImage(QRectF(leftOf(sprite) + kBleed, kBleed, kIcon, kIcon), reader.read());
        }
        QFont font = QGuiApplication::font();
        font.setPixelSize(13);
        font.setWeight(QFont::Bold);
        painter.setFont(font);
        painter.setPen(Qt::white);
        for (int digit = 0; digit < 10; ++digit) {
            painter.drawText(QRectF(leftOf(Zero + digit), kBleed, kDigit + 2 * kBleed, kIcon), Qt::AlignCenter,
                             QString::number(digit));
        }
    }
    QImage shadow = marks;
    {
        QPainter painter(&shadow);
        painter.setCompositionMode(QPainter::CompositionMode_SourceIn);
        painter.fillRect(QRectF({}, kSheet), Qt::black);
    }
    // White marks have to stand out from a white photo, too, so the shadow surrounds them.
    QPainter painter(&sheet);
    painter.setOpacity(0.16);
    for (const QPointF offset : {QPointF(-1, 0), QPointF(1, 0), QPointF(0, -1), QPointF(-1, 1), QPointF(0, 1),
                                 QPointF(1, 1), QPointF(0, 2)})
        painter.drawImage(offset, shadow);
    painter.setOpacity(1);
    painter.drawImage(QPointF(), marks);
    painter.end();
    sheet.setDevicePixelRatio(1);
    return sheet;
}

void placeMarks(const QRectF &tile, const TileMarks &marks, qreal taken, std::vector<MarkQuad> &quads)
{
    const qreal top = tile.top() + kInset;
    qreal right = tile.right() - kInset;
    if (marks.shared) {
        quads.push_back(quad(Shared, {right - kIcon, top}));
        right -= kIcon + kGap;
    }
    if (showsStack(tile.width(), marks)) {
        qreal left = right - stackWidth(marks.stack);
        quads.push_back(quad(Stack, {left, top}));
        left += kIcon + kDigitGap;
        for (const char digit : std::to_string(marks.stack)) {
            quads.push_back(quad(Zero + digit - '0', {left, top}));
            left += kDigit;
        }
    }
    if (marks.live)
        quads.push_back(quad(Live, tile.bottomRight() - QPointF(kInset + taken + kIcon, kInset + kIcon)));
}

qreal topMarksWidth(qreal tileWidth, const TileMarks &marks)
{
    const bool stack = showsStack(tileWidth, marks);
    if (!marks.shared && !stack)
        return 0;
    return kInset + (marks.shared ? kIcon : 0) + (stack ? stackWidth(marks.stack) : 0)
        + (marks.shared && stack ? kGap : 0);
}
