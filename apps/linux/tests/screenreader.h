#pragma once

#include <QAccessible>
#include <QStringList>

#include <utility>

// Hears what is announced for as long as it lives, as if a screen reader ran.
class ScreenReader
{
public:
    ScreenReader()
    {
        heard().clear();
        QAccessible::setActive(true);
        m_before = QAccessible::installUpdateHandler([](QAccessibleEvent *event) {
            if (event->type() == QAccessible::Announcement)
                heard().append(static_cast<QAccessibleAnnouncementEvent *>(event)->message());
        });
    }
    ~ScreenReader()
    {
        QAccessible::installUpdateHandler(m_before);
        QAccessible::setActive(false);
    }
    Q_DISABLE_COPY_MOVE(ScreenReader)

    // Since it was asked last.
    static QStringList takeHeard() { return std::exchange(heard(), {}); }

private:
    // Qt takes no more than a plain function.
    static QStringList &heard()
    {
        static QStringList announced;
        return announced;
    }

    QAccessible::UpdateHandler m_before = nullptr;
};
