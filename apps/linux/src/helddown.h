#pragma once

#include <QObject>
#include <QSet>

// Knows which keys, buttons and fingers are down in the app, whatever takes them, and whether a field is written in.
class HeldDown : public QObject
{
    Q_OBJECT

public:
    explicit HeldDown(QObject *parent = nullptr);

    bool isAny() const;
    // Whether what went down last was a key.
    bool isByKeys() const;

    bool eventFilter(QObject *watched, QEvent *event) override;

signals:
    // Once whatever takes the last one's end is done with it, and no field is written in.
    void letGo();

private:
    void tellIfLetGo(bool wasAny);

    QSet<quint32> m_keys;
    Qt::MouseButtons m_buttons;
    bool m_touched = false;
    bool m_written = false;
    bool m_byKeys = false;
};
