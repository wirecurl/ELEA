#pragma once

#include "idlewatch.h"
#include "photolibrary.h"

#include <QObject>
#include <QPointer>
#include <QtQml/qqmlregistration.h>

// The area of what the user hides, which the server alone tells once it got the password of the account. The photos
// come through Assets.Hidden. It closes when nobody was there for as long as the server keeps it open.
class HiddenArea : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoLibrary *library READ library WRITE setLibrary NOTIFY libraryChanged)
    Q_PROPERTY(bool open READ isOpen NOTIFY openChanged)
    // The server is being asked; what else is wanted waits for it.
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)
    // Why it did not open with the last password.
    Q_PROPERTY(PhotoLibrary::Problem problem READ problem NOTIFY problemChanged)

public:
    enum class Action { Unhide, Trash, Restore, Delete };
    Q_ENUM(Action)

    explicit HiddenArea(QObject *parent = nullptr);
    ~HiddenArea() override;

    PhotoLibrary *library() const;
    void setLibrary(PhotoLibrary *library);
    bool isOpen() const;
    bool busy() const;
    PhotoLibrary::Problem problem() const;

    Q_INVOKABLE void unlock(const QString &password);
    Q_INVOKABLE void lock();
    // Somebody is there, though they touch nothing.
    Q_INVOKABLE void touch();
    Q_INVOKABLE void forgetProblem();
    Q_INVOKABLE void change(HiddenArea::Action action, const QList<qint64> &keys);

signals:
    void libraryChanged();
    void openChanged();
    void busyChanged();
    void problemChanged();
    void changed(HiddenArea::Action action, int count);
    void failed(PhotoLibrary::Problem problem, const QString &details);

private:
    void follow();
    void keepOpen();
    void setBusy(bool busy);
    void setProblem(PhotoLibrary::Problem problem);

    QPointer<PhotoLibrary> m_library;
    bool m_open = false;
    bool m_busy = false;
    PhotoLibrary::Problem m_problem = PhotoLibrary::Problem::None;
    IdleWatch m_watch;
};
