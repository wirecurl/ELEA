#pragma once

#include "tilenotes.h"
#include "timelineitem.h"

#include <QColor>
#include <QFont>
#include <QPointer>
#include <QQuickItem>
#include <QTextLayout>
#include <QtQml/qqmlregistration.h>

// What there is to say of the photos of a timeline, such as by which text a search found them, at the foot of their
// tiles. It lies over the timeline and goes with it; the text is laid out once for each tile and only moved from then on.
class FoundNotes : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(TimelineItem *timeline READ timeline WRITE setTimeline NOTIFY timelineChanged)
    Q_PROPERTY(TileNotes *source READ source WRITE setSource NOTIFY sourceChanged)
    Q_PROPERTY(QColor color READ color WRITE setColor NOTIFY colorChanged)
    // Of what was looked for.
    Q_PROPERTY(QColor foundColor READ foundColor WRITE setFoundColor NOTIFY foundColorChanged)

public:
    struct Line
    {
        QString text;
        // The parts of it that were looked for.
        QList<QTextLayout::FormatRange> found;
    };

    explicit FoundNotes(QQuickItem *parent = nullptr);

    TimelineItem *timeline() const;
    void setTimeline(TimelineItem *timeline);
    TileNotes *source() const;
    void setSource(TileNotes *source);
    QColor color() const;
    void setColor(const QColor &color);
    QColor foundColor() const;
    void setFoundColor(const QColor &color);

    // One line that is no wider than `room`: what stands around the first words that were found makes room for them.
    static Line fitted(const QList<FoundPiece> &pieces, qreal room, const QFont &font, const QTextCharFormat &found);

signals:
    void timelineChanged();
    void sourceChanged();
    void colorChanged();
    void foundColorChanged();

protected:
    QSGNode *updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *data) override;
    void itemChange(ItemChange change, const ItemChangeData &value) override;

private:
    void renew();

    QPointer<TimelineItem> m_timeline;
    QPointer<TileNotes> m_source;
    QColor m_color = Qt::white;
    QColor m_foundColor = Qt::yellow;
    // Changes when every note has to be laid out again.
    quint64 m_edition = 0;
};
