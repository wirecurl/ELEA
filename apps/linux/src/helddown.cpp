#include "helddown.h"

#include <QCoreApplication>
#include <QEvent>
#include <QKeyEvent>
#include <QMouseEvent>

namespace {

// With another modifier held at its end a key may have another name than at its beginning.
quint32 nameOf(const QKeyEvent &event)
{
    return event.nativeScanCode() ? event.nativeScanCode() : quint32(event.key());
}

} // namespace

HeldDown::HeldDown(QObject *parent)
    : QObject(parent)
{
    QCoreApplication::instance()->installEventFilter(this);
}

bool HeldDown::isAny() const
{
    return !m_keys.isEmpty() || m_buttons != Qt::NoButton || m_touched;
}

bool HeldDown::eventFilter(QObject *watched, QEvent *event)
{
    const bool wasAny = isAny();
    switch (event->type()) {
    // Before a shortcut or an item takes it.
    case QEvent::ShortcutOverride:
    case QEvent::KeyPress:
        m_keys.insert(nameOf(*static_cast<QKeyEvent *>(event)));
        break;
    case QEvent::KeyRelease:
        if (!static_cast<QKeyEvent *>(event)->isAutoRepeat())
            m_keys.remove(nameOf(*static_cast<QKeyEvent *>(event)));
        break;
    case QEvent::MouseButtonPress:
    case QEvent::MouseButtonDblClick:
    case QEvent::MouseButtonRelease:
        m_buttons = static_cast<QMouseEvent *>(event)->buttons();
        break;
    case QEvent::TouchBegin:
        m_touched = true;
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
    if (wasAny && !isAny())
        QMetaObject::invokeMethod(this, &HeldDown::letGo, Qt::QueuedConnection);
    return QObject::eventFilter(watched, event);
}
