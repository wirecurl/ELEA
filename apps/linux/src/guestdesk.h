#pragma once

#include "guestfiles.h"
#include "photolibrary.h"

#include <QObject>
#include <QPointer>
#include <QtQml/qqmlregistration.h>

#include <deque>

// How much guests sent there is to decide about, and what the user decides. It goes on when the page of the files is
// left, so what came of a decision is told all the same.
class GuestDesk : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_CLASSINFO("RegisterEnumClassesUnscoped", "false")
    Q_PROPERTY(PhotoLibrary *library READ library WRITE setLibrary NOTIFY libraryChanged)
    // Whether the server lets guests send anything, as far as it said.
    Q_PROPERTY(bool enabled READ enabled NOTIFY changed)
    Q_PROPERTY(int waiting READ waiting NOTIFY changed)
    Q_PROPERTY(int refused READ refused NOTIFY changed)
    // Whether there is anything to see, or could be.
    Q_PROPERTY(bool offered READ offered NOTIFY changed)
    // A decision is on its way to the server; others wait for it.
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)

public:
    enum class Decision { Accept, Refuse, Restore, Delete };
    Q_ENUM(Decision)

    explicit GuestDesk(QObject *parent = nullptr);

    PhotoLibrary *library() const;
    void setLibrary(PhotoLibrary *library);
    bool enabled() const;
    int waiting() const;
    int refused() const;
    bool offered() const;
    bool busy() const;

    // About these of the files; to accept, only those that can be taken in.
    Q_INVOKABLE void decide(GuestDesk::Decision decision, GuestFiles *files, const QList<qint64> &keys);
    // Lets files the user refused just now wait again; that they are back says enough.
    Q_INVOKABLE void undoRefusal(const QStringList &ids);

    // Takes what the library has.
    void setSummary(const elea::bridge::GuestSummary &summary);

signals:
    void libraryChanged();
    void changed();
    void busyChanged();
    // albums names those the files were for, as one text.
    void done(GuestDesk::Decision decision, const QStringList &ids, const QString &albums);
    // known: whether the list was read since and shows what the server has.
    void failed(PhotoLibrary::Problem problem, const QString &details, bool known);

private:
    struct Order
    {
        Decision decision;
        QStringList ids;
        QString albums;
        bool told;
    };

    void follow();
    void send(Order order);
    void take(const Order &order);
    void finish(const Order &order, const elea::bridge::Outcome &outcome);

    QPointer<PhotoLibrary> m_library;
    bool m_known = false;
    bool m_enabled = false;
    int m_waiting = 0;
    int m_refused = 0;
    // The first is on its way.
    std::deque<Order> m_orders;
};
