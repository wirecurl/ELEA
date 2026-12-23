#pragma once

#include "assets.h"

#include <QList>
#include <QPointer>

// The photos of one stack as a view shows them, the earliest first; none for a photo that stands for itself.
class StackAssets : public Assets
{
    Q_OBJECT
    QML_ELEMENT
    // Of the photos, in order; what shows them is made anew only when they change.
    Q_PROPERTY(QList<qint64> keys READ keys NOTIFY keysChanged)
    // Index of the key photo; -1 when the view does not show it.
    Q_PROPERTY(int keyPhoto READ keyPhoto NOTIFY reset)

public:
    explicit StackAssets(QObject *parent = nullptr);

    QList<qint64> keys() const;
    int keyPhoto() const;

    // Shows the stack a photo is in. It is read once: open it again when the view was reset.
    Q_INVOKABLE void open(Assets *view, qint64 photo);

signals:
    void keysChanged();

private:
    QList<qint64> m_keys;
    qint64 m_keyPhoto = -1;
};
