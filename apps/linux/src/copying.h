#pragma once

#include "photolibrary.h"
#include "photoversions.h"

#include <QObject>
#include <QPointer>
#include <QTimer>
#include <QUrl>
#include <QVariantMap>
#include <QtQml/qqmlregistration.h>

// Has the server make copies of photos and videos to pass on and saves them: first order(), then save() with where they
// go, or cancel().
class Copying : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    // As for Exporter.
    Q_CLASSINFO("RegisterEnumClassesUnscoped", "false")
    Q_PROPERTY(PhotoLibrary *library MEMBER m_library)
    Q_PROPERTY(Status status READ status NOTIFY statusChanged)
    // Why the order was not taken, while the status is None, or what kept the copies from being saved once it is Done.
    Q_PROPERTY(PhotoLibrary::Problem problem READ problem NOTIFY statusChanged)
    // What to call a single copy; empty for several.
    Q_PROPERTY(QString suggestedName READ suggestedName NOTIFY statusChanged)
    // Once it is Done: how many are there and how many are not, the name of the first and the folder.
    Q_PROPERTY(int saved READ saved NOTIFY statusChanged)
    Q_PROPERTY(int missing READ missing NOTIFY statusChanged)
    Q_PROPERTY(QString fileName READ fileName NOTIFY statusChanged)
    Q_PROPERTY(QUrl folder READ folder NOTIFY statusChanged)
    // How many there are to be, how many of them the server is done with, and how many it has handed over.
    Q_PROPERTY(int total READ total NOTIFY progressed)
    Q_PROPERTY(int made READ made NOTIFY progressed)
    Q_PROPERTY(int fetched READ fetched NOTIFY progressed)
    // How much of all is here, from 0 to 1.
    Q_PROPERTY(qreal arrived READ arrived NOTIFY progressed)

public:
    enum class Status { None, Ordering, Ordered, Saving, Done };
    Q_ENUM(Status)

    explicit Copying(QObject *parent = nullptr);
    ~Copying() override;

    Status status() const;
    PhotoLibrary::Problem problem() const;
    QString suggestedName() const;
    int saved() const;
    int missing() const;
    QString fileName() const;
    QUrl folder() const;
    int total() const;
    int made() const;
    int fetched() const;
    qreal arrived() const;

    // {longestSide, text} as the user wanted copies last.
    Q_INVOKABLE QVariantMap last() const;
    // A `longestSide` of 0 is full size, an empty `text` none. A single photo is copied in what is ticked of `versions`.
    Q_INVOKABLE void order(const QList<qint64> &keys, int longestSide, bool keepPlace, const QString &text,
                           const PhotoVersions *versions = nullptr);
    // Saves the only copy as the local file `target`, or several into the local folder. Nothing is replaced there. Once
    // it is Done it can be asked again for what is missing, there or elsewhere.
    Q_INVOKABLE void save(const QUrl &target);
    // As save(), where it went before.
    Q_INVOKABLE void saveAgain();
    // Ends what runs. Copies that are saved stay, and nothing half.
    Q_INVOKABLE void cancel();

    // Take what the library says; order() and save() call them.
    void setProgress(const elea::bridge::CopyingProgress &progress);
    void setSaved(const elea::bridge::SavedCopies &saved);

signals:
    void statusChanged();
    void progressed();

private:
    void setStatus(Status status, PhotoLibrary::Problem problem = PhotoLibrary::Problem::None);
    void forget();

    QPointer<PhotoLibrary> m_library;
    Status m_status = Status::None;
    PhotoLibrary::Problem m_problem = PhotoLibrary::Problem::None;
    PhotoLibrary::CopyControl m_control;
    PhotoLibrary::CopyOrder m_order;
    QUrl m_target;
    QStringList m_files;
    int m_missing = 0;
    elea::bridge::CopyingProgress m_progress{};
    // Looks how far it is, which does not tell.
    QTimer m_look;
    // Only the latest order reports.
    quint64 m_generation = 0;
};
