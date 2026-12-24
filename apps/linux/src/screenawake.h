#pragma once

#include <QObject>
#include <QString>
#include <QtQml/qqmlregistration.h>

#include <memory>

// Keeps the screen from turning off and locking while active, where the desktop offers org.freedesktop.ScreenSaver.
// Nothing waits for its answers, and an app that is gone keeps no screen on, as the desktop then lets go by itself.
class ScreenAwake : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(bool active READ active WRITE setActive NOTIFY activeChanged)
    // What the desktop may show as the cause; read when it becomes active.
    Q_PROPERTY(QString reason MEMBER m_reason)

public:
    explicit ScreenAwake(QObject *parent = nullptr);
    ~ScreenAwake() override;

    bool active() const;
    void setActive(bool active);

signals:
    void activeChanged();

private:
    struct Hold;

    void take();
    void letGo();

    bool m_active = false;
    QString m_reason;
    std::shared_ptr<Hold> m_hold;
};
