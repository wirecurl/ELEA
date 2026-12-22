#pragma once

#include <QPointer>
#include <QQuickItem>
#include <QtQml/qqmlregistration.h>

class QQuickWindow;

// Reports the back button of a mouse anywhere in the item's window. It watches the window itself,
// so no item under the pointer can take the press first.
class MouseBackButton : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT

public:
    explicit MouseBackButton(QQuickItem *parent = nullptr);
    ~MouseBackButton() override;

    bool eventFilter(QObject *watched, QEvent *event) override;

signals:
    void pressed();

protected:
    void itemChange(ItemChange change, const ItemChangeData &data) override;

private:
    void watch(QQuickWindow *window);

    QPointer<QQuickWindow> m_window;
};
