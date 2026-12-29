#pragma once

#include "photolibrary.h"

#include <QElapsedTimer>
#include <QObject>
#include <QPointer>
#include <QtQml/qqmlregistration.h>

#include <vector>

// The part of a video that is to be shown, until it is saved. All times are in milliseconds of the whole.
class TrimDraft : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoLibrary *library MEMBER m_library)
    // -1 for none.
    Q_PROPERTY(qint64 key READ key NOTIFY opened)
    // How long all of the video is; 0 while the server has not said, and then it cannot be trimmed.
    Q_PROPERTY(qint64 whole READ whole NOTIFY opened)
    Q_PROPERTY(qint64 start READ start NOTIFY changed)
    Q_PROPERTY(qint64 end READ end NOTIFY changed)
    Q_PROPERTY(bool showsWhole READ showsWhole NOTIFY changed)
    // For a player that has all of the video and is to keep to the part.
    Q_PROPERTY(VideoExtent extent READ extent NOTIFY changed)
    // Whether it differs from what the video shows.
    Q_PROPERTY(bool unsaved READ isUnsaved NOTIFY changed)
    Q_PROPERTY(bool canUndo READ canUndo NOTIFY changed)
    Q_PROPERTY(bool canRedo READ canRedo NOTIFY changed)
    // How much later than chosen the file of the part begins that others get; 0 when it is not worth a word.
    Q_PROPERTY(qint64 delay READ delay NOTIFY changed)

public:
    using QObject::QObject;

    qint64 key() const { return m_key; }
    qint64 whole() const { return m_whole; }
    qint64 start() const { return part().start; }
    qint64 end() const { return part().end; }
    bool showsWhole() const { return part() == Part{0, m_whole}; }
    VideoExtent extent() const;
    bool isUnsaved() const { return part() != m_saved; }
    bool canUndo() const { return m_step > 0; }
    bool canRedo() const { return m_step + 1 < m_steps.size(); }
    qint64 delay() const;

    Q_INVOKABLE void open(qint64 key);
    // As near as the other end allows, of which at least a second stays, or all of a shorter video.
    Q_INVOKABLE void setStart(qint64 at);
    Q_INVOKABLE void setEnd(qint64 at);
    // A part the video showed before.
    Q_INVOKABLE void choose(qint64 start, qint64 end);
    Q_INVOKABLE void showWhole();
    Q_INVOKABLE void undo();
    Q_INVOKABLE void redo();
    // Of a place in the video or a length, to a tenth of a second.
    Q_INVOKABLE static QString placeText(qint64 ms);
    // That the file of the part begins this much later than chosen.
    Q_INVOKABLE static QString delayText(qint64 delay);
    // What PhotoLibrary::turn() returns, for undoTrim().
    Q_INVOKABLE QVariant save();

    // Begins with what the library says of a video.
    void setTrimming(qint64 key, const elea::bridge::Trimming &trimming);

signals:
    void opened();
    void changed();

private:
    struct Part
    {
        qint64 start = 0;
        qint64 end = 0;
        friend bool operator==(const Part &, const Part &) = default;
    };
    enum class Edge { None, Start, End };

    const Part &part() const { return m_steps[m_step]; }
    qint64 least() const;
    void change(Part part, Edge edge);
    void goTo(std::size_t step);

    QPointer<PhotoLibrary> m_library;
    qint64 m_key = -1;
    qint64 m_whole = 0;
    qint64 m_delay = 0;
    Part m_saved;
    // Since the video was opened; there is always one.
    std::vector<Part> m_steps{Part{}};
    std::size_t m_step = 0;
    // The end that moved last, and when: one move of it is one step.
    Edge m_moved = Edge::None;
    QElapsedTimer m_since;
};
