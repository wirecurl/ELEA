#include "helddown.h"

#include <QEvent>
#include <QGuiApplication>
#include <QInputMethodQueryEvent>
#include <QKeyEvent>
#include <QMouseEvent>

namespace {

// With another modifier held at its end a key may have another name than at its beginning.
quint32 nameOf(const QKeyEvent &event)
{
    return event.nativeScanCode() ? event.nativeScanCode() : quint32(event.key());
}

bool isField(QObject *item)
{
    QInputMethodQueryEvent query(Qt::ImEnabled);
    return item && QCoreApplication::sendEvent(item, &query) && query.value(Qt::ImEnabled).toBool();
}

} // namespace

HeldDown::HeldDown(QObject *parent)
    : QObject(parent)
    , m_written(isField(QGuiApplication::focusObject()))
{
    QCoreApplication::instance()->installEventFilter(this);
    connect(qGuiApp, &QGuiApplication::focusObjectChanged, this, [this](QObject *item) {
        const bool wasAny = isAny();
        m_written = isField(item);
        tellIfLetGo(wasAny);
    });
}

bool HeldDown::isAny() const
{
    return !m_keys.isEmpty() || m_buttons != Qt::NoButton || m_touched || m_written;
}

bool HeldDown::isByKeys() const
{
    return m_byKeys;
}

bool HeldDown::eventFilter(QObject *watched, QEvent *event)
{
    const bool wasAny = isAny();
    switch (event->type()) {
    // Before a shortcut or an item takes it.
    case QEvent::ShortcutOverride:
    case QEvent::KeyPress:
        m_keys.insert(nameOf(*static_cast<QKeyEvent *>(event)));
        m_byKeys = true;
        break;
    case QEvent::KeyRelease:
        if (!static_cast<QKeyEvent *>(event)->isAutoRepeat())
            m_keys.remove(nameOf(*static_cast<QKeyEvent *>(event)));
        break;
    case QEvent::MouseButtonPress:
    case QEvent::MouseButtonDblClick:
    case QEvent::MouseButtonRelease:
        m_buttons = static_cast<QMouseEvent *>(event)->buttons();
        m_byKeys = false;
        break;
    case QEvent::TouchBegin:
        m_touched = true;
        m_byKeys = false;
        break;
    case QEvent::TouchEnd:
    case QEvent::TouchCancel:
        m_touched = false;
        break;
    case QEvent::ApplicationStateChange:
        // Another app gets the end of what is held.
        if (static_cast<QApplicationStateChangeEvent *>(event)->applicationState() != Qt::ApplicationActive) {
            m_keys.clear();
            m_buttons = Qt::NoButton;
            m_touched = false;
        }
        break;
    default:
        break;
    }
    tellIfLetGo(wasAny);
    return QObject::eventFilter(watched, event);
}

void HeldDown::tellIfLetGo(bool wasAny)
{
    if (wasAny && !isAny())
        QMetaObject::invokeMethod(this, &HeldDown::letGo, Qt::QueuedConnection);
}
