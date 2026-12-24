#include "screenawake.h"

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QGuiApplication>

#include <optional>

using namespace Qt::StringLiterals;

namespace {

QDBusPendingCall call(const QString &method, const QVariantList &arguments)
{
    QDBusMessage message = QDBusMessage::createMethodCall(u"org.freedesktop.ScreenSaver"_s, u"/org/freedesktop/ScreenSaver"_s,
                                                          u"org.freedesktop.ScreenSaver"_s, method);
    message.setArguments(arguments);
    message.setAutoStartService(false);
    return QDBusConnection::sessionBus().asyncCall(message);
}

} // namespace

// What was asked of the desktop, which may answer only once nobody wants it any more.
struct ScreenAwake::Hold
{
    bool wanted = true;
    std::optional<uint> cookie;
};

ScreenAwake::ScreenAwake(QObject *parent)
    : QObject(parent)
{
}

ScreenAwake::~ScreenAwake()
{
    letGo();
}

bool ScreenAwake::active() const
{
    return m_active;
}

void ScreenAwake::setActive(bool active)
{
    if (active == m_active)
        return;
    m_active = active;
    if (active)
        take();
    else
        letGo();
    emit activeChanged();
}

void ScreenAwake::take()
{
    m_hold = std::make_shared<Hold>();
    auto *watcher = new QDBusPendingCallWatcher(call(u"Inhibit"_s, {QGuiApplication::applicationDisplayName(), m_reason}));
    connect(watcher, &QDBusPendingCallWatcher::finished, watcher, [hold = m_hold](QDBusPendingCallWatcher *done) {
        done->deleteLater();
        const QDBusPendingReply<uint> reply = *done;
        // Without the service, or refused by it, the screen does what it always does.
        if (reply.isError())
            return;
        if (hold->wanted)
            hold->cookie = reply.value();
        else
            call(u"UnInhibit"_s, {reply.value()});
    });
}

void ScreenAwake::letGo()
{
    if (!m_hold)
        return;
    m_hold->wanted = false;
    if (m_hold->cookie)
        call(u"UnInhibit"_s, {*m_hold->cookie});
    m_hold.reset();
}
