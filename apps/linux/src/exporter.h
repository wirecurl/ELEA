#pragma once

#include "photolibrary.h"

#include <QObject>
#include <QPointer>
#include <QUrl>
#include <QtQml/qqmlregistration.h>

// Saves originals into a folder; the status tells about the latest export.
class Exporter : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    // QML takes in the enums of PhotoLibrary with its properties here, whose value names clash without their enum.
    Q_CLASSINFO("RegisterEnumClassesUnscoped", "false")
    Q_PROPERTY(PhotoLibrary *library READ library WRITE setLibrary NOTIFY libraryChanged)
    Q_PROPERTY(Status status READ status NOTIFY statusChanged)
    Q_PROPERTY(PhotoLibrary::Problem problem READ problem NOTIFY statusChanged)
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
    QString fileName() const;
    QUrl folder() const;

    // Saves the original of the asset into the local folder; nothing is replaced there.
    Q_INVOKABLE void exportOriginal(qint64 key, const QUrl &folder);
    // Takes the answer of the latest export; exportOriginal() calls it.
    void setResult(const elea::bridge::ExportResult &result);

signals:
    void libraryChanged();
    void statusChanged();

private:
    void setStatus(Status status, PhotoLibrary::Problem problem, const QString &path);

    QPointer<PhotoLibrary> m_library;
    Status m_status = Status::None;
    PhotoLibrary::Problem m_problem = PhotoLibrary::Problem::None;
    QString m_path;
    // Only the latest export reports.
    quint64 m_generation = 0;
};
