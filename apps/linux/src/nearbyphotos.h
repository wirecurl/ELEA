#pragma once

#include "photolibrary.h"

#include <QList>
#include <QObject>
#include <QPointer>
#include <QTimer>
#include <QtQml/qqmlregistration.h>

// Asks the server for photos like one, taken around it. Only the latest question is answered.
class NearbyPhotos : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoLibrary *library READ library WRITE setLibrary NOTIFY libraryChanged)

public:
    explicit NearbyPhotos(QObject *parent = nullptr);

    PhotoLibrary *library() const;
    void setLibrary(PhotoLibrary *library);

    Q_INVOKABLE void find(qint64 key);

signals:
    void libraryChanged();
    // The answer takes long enough for the user to wonder.
    void waiting();
    // In the order they were taken, the photo asked about among them.
    void found(qint64 key, const QList<qint64> &keys);
    void failed(PhotoLibrary::Problem problem, const QString &details);

private:
    void cancel();

    QPointer<PhotoLibrary> m_library;
    QTimer m_patience;
    quint64 m_question = 0;
};
