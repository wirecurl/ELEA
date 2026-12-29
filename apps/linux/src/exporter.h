#pragma once

#include "photolibrary.h"

#include <QObject>
#include <QPointer>
#include <QTimer>
#include <QUrl>
#include <QtQml/qqmlregistration.h>

// Saves originals into a folder, of a trimmed video the part it shows; the status tells about the latest export.
class Exporter : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    // QML takes in the enums of PhotoLibrary with its properties here, whose value names clash without their enum.
    Q_CLASSINFO("RegisterEnumClassesUnscoped", "false")
    Q_PROPERTY(PhotoLibrary *library READ library WRITE setLibrary NOTIFY libraryChanged)
    Q_PROPERTY(Status status READ status NOTIFY statusChanged)
    Q_PROPERTY(PhotoLibrary::Problem problem READ problem NOTIFY statusChanged)
    // Whether the server has still to make the file.
    Q_PROPERTY(bool waiting READ isWaiting NOTIFY waitingChanged)
    // The name the latest file was saved under, and its folder.
    Q_PROPERTY(QString fileName READ fileName NOTIFY statusChanged)
    Q_PROPERTY(QUrl folder READ folder NOTIFY statusChanged)

public:
    enum class Status { None, Exporting, Done, Failed };
    Q_ENUM(Status)

    explicit Exporter(QObject *parent = nullptr);

    PhotoLibrary *library() const;
    void setLibrary(PhotoLibrary *library);
    Status status() const;
    PhotoLibrary::Problem problem() const;
    bool isWaiting() const;
    QString fileName() const;
    QUrl folder() const;

    // Saves the original of the asset into the local folder; nothing is replaced there.
    Q_INVOKABLE void exportOriginal(qint64 key, const QUrl &folder);
    // Ends the export that runs and leaves no file, unless it is done by then.
    Q_INVOKABLE void cancel();
    // Takes the answer of the latest export; exportOriginal() calls it.
    void setResult(const elea::bridge::ExportResult &result);

signals:
    void libraryChanged();
    void statusChanged();
    void waitingChanged();

private:
    void setWaiting(bool waiting);
    void setStatus(Status status, PhotoLibrary::Problem problem, const QString &path);

    QPointer<PhotoLibrary> m_library;
    Status m_status = Status::None;
    PhotoLibrary::Problem m_problem = PhotoLibrary::Problem::None;
    QString m_path;
    PhotoLibrary::ExportControl m_control;
    bool m_waiting = false;
    // Looks how far the export is, which does not tell.
    QTimer m_look;
    // Only the latest export reports.
    quint64 m_generation = 0;
};
