#pragma once

#include "photolibrary.h"

#include <QDate>
#include <QObject>
#include <QPointer>
#include <QTime>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

#include <optional>

// A correction of when some assets were taken, while the user makes it: what they start from, as the server says, what
// was entered, and what would come of it.
class CaptureTimes : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoLibrary *library MEMBER m_library)
    Q_PROPERTY(Status status READ status NOTIFY changed)
    // Meaningful when the status is Failed.
    Q_PROPERTY(PhotoLibrary::Problem problem READ problem NOTIFY changed)
    Q_PROPERTY(int count READ count NOTIFY changed)
    // How many have no capture time, which only setting one changes.
    Q_PROPERTY(int undated READ undated NOTIFY changed)
    // That the time of a single one was corrected and what its file says; empty when it was not.
    Q_PROPERTY(QString corrected READ corrected NOTIFY changed)

    Q_PROPERTY(Mode mode READ mode WRITE setMode NOTIFY changed)
    // The day to set as an ISO date, where they were taken; empty while there is none.
    Q_PROPERTY(QString day READ day WRITE setDay NOTIFY changed)
    Q_PROPERTY(QString dayText READ dayText NOTIFY changed)
    // As typed; readable() turns what can be read into its usual form.
    Q_PROPERTY(QString time READ time WRITE setTime NOTIFY changed)
    Q_PROPERTY(bool timeValid READ timeValid NOTIFY changed)
    // Seconds east of UTC, or undefined while unknown: with the time to set, and on its own.
    Q_PROPERTY(QVariant offset READ offset WRITE setOffset NOTIFY changed)
    // [{value, label}] to choose the offset from.
    Q_PROPERTY(QVariantList offsets READ offsets NOTIFY offsetsChanged)
    // Seconds to shift by, back when negative.
    Q_PROPERTY(qint64 shift READ shift WRITE setShift NOTIFY changed)

    // [{before, after}] of the earliest and the latest, or of the only one; empty while nothing would change.
    Q_PROPERTY(QVariantList outcomes READ outcomes NOTIFY changed)
    // The server takes a time from 1800 to tomorrow.
    Q_PROPERTY(bool implausible READ implausible NOTIFY changed)
    Q_PROPERTY(bool ready READ ready NOTIFY changed)

public:
    enum class Status { None, Asking, Ready, Failed };
    Q_ENUM(Status)
    enum class Mode { Set, Shift, Offset };
    Q_ENUM(Mode)

    explicit CaptureTimes(QObject *parent = nullptr);

    Status status() const;
    PhotoLibrary::Problem problem() const;
    int count() const;
    int undated() const;
    QString corrected() const;
    Mode mode() const;
    void setMode(Mode mode);
    QString day() const;
    void setDay(const QString &day);
    QString dayText() const;
    QString time() const;
    void setTime(const QString &time);
    bool timeValid() const;
    QVariant offset() const;
    void setOffset(const QVariant &offset);
    QVariantList offsets() const;
    qint64 shift() const;
    void setShift(qint64 seconds);
    QVariantList outcomes() const;
    bool implausible() const;
    bool ready() const;

    // Asks the server about the assets with these keys and starts over from what it says.
    Q_INVOKABLE void ask(const QList<qint64> &keys);
    // The assets asked about.
    Q_INVOKABLE QList<qint64> keys() const;
    // The time as typed in its usual form, or as it is when it cannot be read.
    Q_INVOKABLE QString readable() const;

    // What was entered; nothing while something is missing.
    std::optional<elea::bridge::Correction> correction() const;
    // The assets it changes.
    QList<qint64> affected() const;

    // What the server answered.
    void setResult(const elea::bridge::CaptureTimes &result);

signals:
    void changed();
    void offsetsChanged();

private:
    // What the correction makes of a time; nothing while something is missing.
    std::optional<elea::bridge::Moment> changedFrom(const std::optional<elea::bridge::Moment> &moment) const;
    std::optional<elea::bridge::Moment> first() const;
    std::optional<elea::bridge::Moment> last() const;
    void readOffsets();

    QPointer<PhotoLibrary> m_library;
    // Skips answers to questions that were overtaken while they ran.
    quint64 m_generation = 0;
    Status m_status = Status::None;
    PhotoLibrary::Problem m_problem = PhotoLibrary::Problem::None;
    QList<qint64> m_keys;
    elea::bridge::CaptureTimes m_times{};
    Mode m_mode = Mode::Set;
    QDate m_day;
    QString m_time;
    std::optional<int> m_offset;
    QVariantList m_offsets;
    qint64 m_shift = 0;
};
