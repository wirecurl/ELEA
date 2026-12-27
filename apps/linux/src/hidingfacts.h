#pragma once

#include "photolibrary.h"

#include <QObject>
#include <QPointer>
#include <QtQml/qqmlregistration.h>

// What hiding photos comes to, which the server knows.
class HidingFacts : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoLibrary *library READ library WRITE setLibrary NOTIFY libraryChanged)
    Q_PROPERTY(State state READ state NOTIFY changed)
    // How many more the stacks of the photos take along.
    Q_PROPERTY(int along READ along NOTIFY changed)
    // How many the others go on seeing in the shared library.
    Q_PROPERTY(int shared READ shared NOTIFY changed)
    // How many disappear for others from albums and links.
    Q_PROPERTY(int leaving READ leaving NOTIFY changed)

public:
    enum class State { Asking, Told, Failed };
    Q_ENUM(State)

    explicit HidingFacts(QObject *parent = nullptr);

    PhotoLibrary *library() const;
    void setLibrary(PhotoLibrary *library);
    State state() const;
    int along() const;
    int shared() const;
    int leaving() const;

    Q_INVOKABLE void ask(const QList<qint64> &keys);

signals:
    void libraryChanged();
    void changed();

private:
    QPointer<PhotoLibrary> m_library;
    State m_state = State::Asking;
    int m_along = 0;
    int m_shared = 0;
    int m_leaving = 0;
    // Counts the questions, so only the answer to the last one is taken.
    int m_asked = 0;
};
