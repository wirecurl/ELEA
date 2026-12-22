#include "mousebackbutton.h"

#include <QMouseEvent>
#include <QQuickWindow>

MouseBackButton::MouseBackButton(QQuickItem *parent)
    : QQuickItem(parent)
{
    // The base constructor already joined the parent's window, before itemChange() was ours.
    watch(window());
}

MouseBackButton::~MouseBackButton()
{
    watch(nullptr);
}

bool MouseBackButton::eventFilter(QObject *watched, QEvent *event)
{
    switch (event->type()) {
    case QEvent::MouseButtonPress:
    case QEvent::MouseButtonDblClick:
    case QEvent::MouseButtonRelease:
        break;
    default:
        return QQuickItem::eventFilter(watched, event);
    }
    if (static_cast<QMouseEvent *>(event)->button() != Qt::BackButton || !isEnabled())
        return QQuickItem::eventFilter(watched, event);
    // A quick second press arrives as a press followed by a double click; only the press counts.
    if (event->type() == QEvent::MouseButtonPress)
        emit pressed();
    return true;
}

void MouseBackButton::itemChange(ItemChange change, const ItemChangeData &data)
{
    if (change == ItemSceneChange)
        watch(data.window);
    QQuickItem::itemChange(change, data);
}

void MouseBackButton::watch(QQuickWindow *window)
{
    if (m_window)
        m_window->removeEventFilter(this);
    m_window = window;
    if (m_window)
        m_window->installEventFilter(this);
}
