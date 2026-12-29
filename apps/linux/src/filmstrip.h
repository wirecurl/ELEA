#pragma once

#include <QAbstractListModel>
#include <QImage>
#include <QList>
#include <QMediaPlayer>
#include <QTimer>
#include <QUrl>
#include <QVideoSink>
#include <QtQml/qqmlregistration.h>

// Pictures of a video at equal distances from its beginning to its end, which come one after the other. There may be
// some missing, as one can do without them.
class FilmStrip : public QAbstractListModel
{
    Q_OBJECT
    QML_ELEMENT
    // An address of its own, as each player needs.
    Q_PROPERTY(QUrl source READ source WRITE setSource NOTIFY sourceChanged)
    // How many times as wide as high the strip is; it begins once that is known.
    Q_PROPERTY(qreal shape READ shape WRITE setShape NOTIFY shapeChanged)

public:
    enum Role {
        // Null until it is there.
        PictureRole = Qt::UserRole + 1
    };

    explicit FilmStrip(QObject *parent = nullptr);

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    QUrl source() const { return m_source; }
    void setSource(const QUrl &source);
    qreal shape() const { return m_shape; }
    void setShape(qreal shape);

    // How many pictures of this size fill a strip.
    static int countFor(qreal shape, QSize picture);

signals:
    void sourceChanged();
    void shapeChanged();

private:
    void begin();
    void take(const QVideoFrame &frame);
    void goTo(qsizetype index);
    void end();

    QUrl m_source;
    qreal m_shape = 0;
    // Of the one that is waited for; none is while there are no pictures yet.
    qsizetype m_next = 0;
    QList<QImage> m_pictures;
    QVideoSink m_sink;
    QMediaPlayer m_player;
    QTimer m_patience;
};
