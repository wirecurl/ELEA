#pragma once

#include "capturetimes.h"
#include "photolibrary.h"

#include <QGeoCoordinate>
#include <QObject>
#include <QPointer>
#include <QtQml/qqmlregistration.h>

#include <functional>

// Corrects when and where assets were taken. Each correction needs the server and ends in done() or failed(); taking
// it back ends in undone() or failed().
class Corrections : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoLibrary *library MEMBER m_library)
    // A correction is on its way; others wait for it.
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)

public:
    enum class Change { Time, OriginalTime, Location, NoLocation, OriginalLocation };
    Q_ENUM(Change)

    explicit Corrections(QObject *parent = nullptr);

    bool busy() const;

    // What was entered there.
    Q_INVOKABLE void correctTime(CaptureTimes *times);
    // Back to what the files say.
    Q_INVOKABLE void resetTime(const QList<qint64> &keys);
    Q_INVOKABLE void setLocation(const QList<qint64> &keys, const QGeoCoordinate &at);
    Q_INVOKABLE void removeLocation(const QList<qint64> &keys);
    Q_INVOKABLE void resetLocation(const QList<qint64> &keys);
    // As done() gave it.
    Q_INVOKABLE void undo(const QString &undo);

    // What the server answered.
    void setResult(Change change, const elea::bridge::Corrected &corrected);

signals:
    void busyChanged();
    // count assets were corrected, which undo() takes back; problem says why the others were not.
    void done(Corrections::Change change, int count, const QString &undo, PhotoLibrary::Problem problem,
              const QString &details);
    void undone();
    void failed(PhotoLibrary::Problem problem, const QString &details);

private:
    void correct(Change change, const QList<qint64> &keys, const elea::bridge::Correction &correction);
    // The answer goes to `then` once this waits no more.
    template<typename Result>
    void start(std::function<Result(const elea::bridge::Library &)> call,
               std::function<void(Corrections &, const Result &)> then);

    QPointer<PhotoLibrary> m_library;
    bool m_busy = false;
};
