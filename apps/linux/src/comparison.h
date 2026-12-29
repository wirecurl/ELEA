#pragma once

#include "assets.h"
#include "comparedview.h"

#include <QList>
#include <QPointF>
#include <QRectF>
#include <QSizeF>
#include <QtQml/qqmlregistration.h>

// Photos beside each other, and what was done with them so far, which changes nothing in the library. As Assets it holds
// those that are still there, taken out or not.
class Comparison : public Assets
{
    Q_OBJECT
    QML_ELEMENT
    // All of them in the order they are numbered, also those that are gone.
    Q_PROPERTY(QList<qint64> keys READ keys NOTIFY keysChanged)
    // Those beside each other: not taken out, and still in the library.
    Q_PROPERTY(QList<qint64> shown READ shown NOTIFY changed)
    // Those taken out that are still in the library, the last one last.
    Q_PROPERTY(QList<qint64> out READ out NOTIFY changed)
    // Those of them all that there is memory for in full size.
    Q_PROPERTY(QList<qint64> full READ full NOTIFY changed)
    // How many bytes the pictures may take besides those on the graphics card.
    Q_PROPERTY(qint64 memory READ memory WRITE setMemory NOTIFY changed)
    // The one the keys act on; -1 without any.
    Q_PROPERTY(qint64 focused READ focused NOTIFY changed)
    // The room for all panes, and how far they are apart.
    Q_PROPERTY(QSizeF room READ room WRITE setRoom NOTIFY arranged)
    Q_PROPERTY(qreal gap READ gap WRITE setGap NOTIFY arranged)
    // Of the size of each pane, so many are in a row.
    Q_PROPERTY(QSizeF pane READ pane NOTIFY arranged)
    Q_PROPERTY(int columns READ columns NOTIFY arranged)
    // How many times larger than they fit, and which of their spots is in the middle.
    Q_PROPERTY(qreal zoom READ zoom NOTIFY viewChanged)
    Q_PROPERTY(QPointF centre READ centre NOTIFY viewChanged)

public:
    // How many photos there may be.
    enum Limit { Least = 2, Most = 12 };
    Q_ENUM(Limit)

    explicit Comparison(QObject *parent = nullptr);

    QList<qint64> keys() const;
    QList<qint64> shown() const;
    QList<qint64> out() const;
    QList<qint64> full() const;
    qint64 memory() const;
    void setMemory(qint64 memory);
    // For a computer with so much of it.
    static qint64 memoryOf(qint64 physical);
    // Which of these photos to show in full size in so much memory: the first of `recent` in any case, then the others
    // of it, then the rest in their order. All are given by their place, and `needs` tells what each one takes.
    static QList<qsizetype> atFullSize(const QList<qint64> &needs, const QList<qsizetype> &recent, qint64 most);
    qint64 focused() const;
    // The stars of one of the assets; 0 for none.
    Q_INVOKABLE int stars(int index) const;
    // How large one of the assets is in full size; empty if that is not known.
    Q_INVOKABLE QSize pixels(int index) const;
    // The photos that had the focus, the last one first.
    QList<qint64> recent() const;
    QSizeF room() const;
    void setRoom(QSizeF room);
    qreal gap() const;
    void setGap(qreal gap);
    QSizeF pane() const;
    int columns() const;
    qreal zoom() const;
    QPointF centre() const;

    // Begins with these photos, those the view does not show itself among them, as of a stack; tells whether there are
    // enough. The focus is on `from`, or else on the first.
    Q_INVOKABLE bool start(Assets *view, const QList<qint64> &keys, qint64 from = -1);

    Q_INVOKABLE void focusOn(qint64 key);
    // The last one stays. The next one takes its place, and the focus it had.
    Q_INVOKABLE void takeOut(qint64 key);
    // To where it was, with the focus.
    Q_INVOKABLE void bringBack(qint64 key);
    // The focus by a row or a column.
    Q_INVOKABLE void step(int columns, int rows);
    // Where a step leads from one of `count` photos.
    static int indexAfter(int index, int count, int columns, int across, int down);

    // By a photo of this aspect, around or by so much of its pane.
    Q_INVOKABLE void zoomBy(qreal factor, QPointF at, qreal aspect);
    Q_INVOKABLE void moveBy(QPointF by, qreal aspect);
    Q_INVOKABLE void fit();
    // Where a photo of this aspect is in a pane; takes all it depends on, so that a binding follows it.
    Q_INVOKABLE static QRectF placed(qreal aspect, qreal zoom, QPointF centre, QSizeF pane);

signals:
    void keysChanged();
    void changed();
    // Apart from changed(), as the room may follow from what was taken out.
    void arranged();
    void viewChanged();
    // So many photos beside each other were deleted or put in the trash elsewhere.
    void lost(int count);

private:
    void follow();
    void arrange();
    void reread();
    void show(const rust::Vec<elea::bridge::AssetRow> &rows);
    void setView(const ComparedView &view);

    QList<qint64> m_keys;
    QList<qint64> m_shown;
    QList<qint64> m_out;
    qint64 m_focused = -1;
    // Its place among those shown, which counts once the photo is gone.
    int m_focusedAt = 0;
    QList<qint64> m_recent;
    QHash<qint64, int> m_stars;
    QHash<qint64, QSize> m_pixels;
    qint64 m_memory;
    QSizeF m_room;
    qreal m_gap = 0;
    Arrangement m_arrangement;
    ComparedView m_view;
};
