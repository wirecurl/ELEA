#pragma once

#include "assets.h"

#include <QAbstractListModel>
#include <QElapsedTimer>
#include <QPointer>
#include <QSet>
#include <QTimer>
#include <QtQml/qqmlregistration.h>

// Which photos and videos of a view show when: from one on in the order of the view, or only the picked ones, and after
// the last over again from where it began. One shows once its picture is there; those without one are passed over.
// The rows are the slides whose pictures are wanted: the one shown, the one below it, and those to come.
class Slideshow : public QAbstractListModel
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(Assets *assets READ assets NOTIFY changed)
    // The asset on the screen; -1 before the first is there.
    Q_PROPERTY(qint64 shown READ shown NOTIFY changed)
    // Where that is in the assets; -1 once it is gone from them.
    Q_PROPERTY(int shownIndex READ shownIndex NOTIFY changed)
    // The one before, which lies below while the other fades in; -1 without one.
    Q_PROPERTY(qint64 under READ under NOTIFY changed)
    // The one after the one it is at; -1 while that one fades in.
    Q_PROPERTY(qint64 upcoming READ upcoming NOTIFY changed)
    // Counts what was shown: a slide may come again right after itself.
    Q_PROPERTY(int turn READ turn NOTIFY turned)
    Q_PROPERTY(bool empty READ empty NOTIFY changed)
    // The slide it is at is not there yet.
    Q_PROPERTY(bool waiting READ waiting NOTIFY changed)
    // Nothing could be shown at all.
    Q_PROPERTY(bool stuck READ stuck NOTIFY changed)
    Q_PROPERTY(bool canGoBack READ canGoBack NOTIFY changed)
    Q_PROPERTY(bool canGoOn READ canGoOn NOTIFY changed)
    // The server gave several no picture, so only what is kept on this computer shows until reached().
    Q_PROPERTY(bool offline READ offline NOTIFY changed)
    // How long a slide stays.
    Q_PROPERTY(int seconds READ seconds WRITE setSeconds NOTIFY secondsChanged)
    // Whether that time goes by.
    Q_PROPERTY(bool running READ running WRITE setRunning NOTIFY runningChanged)
    // Something of the slide still moves, so it stays beyond its time.
    Q_PROPERTY(bool moving READ moving WRITE setMoving NOTIFY movingChanged)

public:
    enum Role {
        PhotoRole = Qt::UserRole,
        // The address of its picture.
        SourceRole,
        VideoRole,
        LiveRole,
    };

    explicit Slideshow(QObject *parent = nullptr);

    Assets *assets() const;
    qint64 shown() const;
    int shownIndex() const;
    qint64 under() const;
    qint64 upcoming() const;
    int turn() const;
    bool empty() const;
    bool waiting() const;
    bool stuck() const;
    bool canGoBack() const;
    bool canGoOn() const;
    bool offline() const;
    int seconds() const;
    void setSeconds(int seconds);
    bool running() const;
    void setRunning(bool running);
    bool moving() const;
    void setMoving(bool moving);

    // From the asset at `from` on, or only those in `only` unless it is empty. To be called once.
    Q_INVOKABLE void start(Assets *assets, int from, const QList<qint64> &only, bool offline);
    Q_INVOKABLE void next();
    Q_INVOKABLE void previous();
    // Tries the pictures that could not be had once more.
    Q_INVOKABLE void retry();
    // Whether the picture of a row is there or cannot be had.
    Q_INVOKABLE void arrived(qint64 photo, bool there);
    // `photo` came in over the slide below, which is out of sight.
    Q_INVOKABLE void covered(qint64 photo);
    // The server answers.
    Q_INVOKABLE void reached();

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

signals:
    void changed();
    void turned();
    void secondsChanged();
    void runningChanged();
    void movingChanged();

private:
    enum class Picture { Loading, There, Missing };

    struct Slide
    {
        qint64 photo;
        // Only a picture that is kept on this computer will do.
        bool kept;
        bool video;
        bool live;
        quint32 version;
        Picture picture = Picture::Loading;
    };

    // A slide, and its place, which counts once the slide is gone.
    struct Position
    {
        qint64 photo = -1;
        int place = 0;
    };

    void take(qint64 photo, bool there);
    void showKept(Slide &slide);
    void follow();
    void choose();
    // Whether the user still has a photo, in the view or elsewhere.
    bool has(qint64 photo) const;
    int size() const;
    qint64 photoAt(int place) const;
    int placeOf(const Position &position) const;
    int following(int place) const;
    Slide *slide(qint64 photo);
    void go(int place);
    void settle();
    bool passOver();
    void show(qint64 photo);
    void newTurn();
    void updateSlides();
    void updateClock();
    void stopClock();
    void goOnWhenDone();

    QPointer<Assets> m_assets;
    QSet<qint64> m_picked;
    // The picked ones in the order of the view.
    QList<qint64> m_chosen;
    Position m_start;
    Position m_goal;
    QList<Slide> m_slides;
    qint64 m_shown = -1;
    qint64 m_under = -1;
    int m_turn = 0;
    bool m_forwards = true;
    // It was sent to the goal, which starts its time also if it shows already.
    bool m_sent = false;
    // How many were passed over since it was sent, and from which place on.
    int m_passed = 0;
    int m_passedFrom = 0;
    // Pictures the server did not give since it last answered.
    int m_failures = 0;
    bool m_offline = false;
    bool m_stuck = false;

    int m_seconds = 5;
    bool m_running = false;
    bool m_moving = false;
    QTimer m_timer;
    QElapsedTimer m_since;
    // Milliseconds the slide has shown so far, without those since the timer runs.
    qint64 m_spent = 0;
};
