#pragma once

#include <QObject>
#include <QSet>

// Knows which keys, buttons and fingers are down in the app, whatever takes them.
class HeldDown : public QObject
{
    Q_OBJECT

public:
    explicit HeldDown(QObject *parent = nullptr);

    bool isAny() const;

    bool eventFilter(QObject *watched, QEvent *event) override;

signals:
    // Once whatever takes the last one's end is done with it.
    void letGo();

private:
    QSet<quint32> m_keys;
    Qt::MouseButtons m_buttons;
    bool m_touched = false;
};
