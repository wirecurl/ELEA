#pragma once

#include "photoeditor.h"

#include <QList>
#include <QObject>
#include <QPointF>
#include <QPointer>
#include <QPolygonF>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

// What an editor does with the spots of its photo, which show another part of it: it sets, chooses, moves and removes
// them, and finds what they are to show on the workers. Points are on the screen, from the corner of the frame.
class SpotTool : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoEditor *editor READ editor WRITE setEditor NOTIFY changed)
    // Whether the spots are what is edited. What was set is still found otherwise.
    Q_PROPERTY(bool active READ isActive WRITE setActive NOTIFY changed)
    // Pixels of the screen for each of the photo.
    Q_PROPERTY(qreal scaling READ scaling WRITE setScaling NOTIFY changed)
    Q_PROPERTY(int most READ most CONSTANT)
    // {seen, place, source, left, top} of each spot: whether the crop leaves anything of it, where it is marked, where
    // the middle of what it shows is, and how much of the photo is left of that and above it, in percent.
    Q_PROPERTY(QVariantList marks READ marks NOTIFY changed)
    // -1 without any.
    Q_PROPERTY(int chosen READ chosen NOTIFY changed)
    // Lines around the chosen spot and around what it shows; none there while that is yet to be found.
    Q_PROPERTY(QList<QPolygonF> outline READ outline NOTIFY changed)
    Q_PROPERTY(QList<QPolygonF> sourceOutline READ sourceOutline NOTIFY changed)
    // Whether the chosen spot is being dragged or something for it is being looked for.
    Q_PROPERTY(bool changing READ isChanging NOTIFY changed)
    // {points, width, outline} of the strokes that become spots as soon as something for them is found, and of the one
    // that is being drawn, which has no outline.
    Q_PROPERTY(QVariantList searched READ searched NOTIFY changed)
    Q_PROPERTY(QVariantList drawn READ drawn NOTIFY changed)
    // Whether something is being looked for that is to be part of the edit.
    Q_PROPERTY(bool searching READ isSearching NOTIFY searchingChanged)
    // Of the chosen spot, else of the next one.
    Q_PROPERTY(qreal size READ size NOTIFY changed)
    Q_PROPERTY(bool copies READ copies WRITE setCopies NOTIFY changed)
    // Whether the size is being changed, under whose outline alone the photo is to be seen.
    Q_PROPERTY(bool sizing READ isSizing NOTIFY changed)
    Q_PROPERTY(bool showsMarks READ showsMarks WRITE setShowsMarks NOTIFY changed)
    Q_PROPERTY(Notice notice READ notice NOTIFY changed)

public:
    // What there is to say about what was done last: what a spot shows may not fit, nothing in the photo does, or it
    // takes no more spots.
    enum class Notice { Nothing, Poor, NoPatch, Full };
    Q_ENUM(Notice)

    // What a pointer would take hold of.
    enum class Under { Outside, Photo, Mark, Chosen, Source };
    Q_ENUM(Under)

    explicit SpotTool(QObject *parent = nullptr);

    PhotoEditor *editor() const;
    void setEditor(PhotoEditor *editor);
    bool isActive() const;
    void setActive(bool active);
    qreal scaling() const;
    void setScaling(qreal scaling);
    static int most();
    QVariantList marks() const;
    int chosen() const;
    QList<QPolygonF> outline() const;
    QList<QPolygonF> sourceOutline() const;
    bool isChanging() const;
    QVariantList searched() const;
    QVariantList drawn() const;
    bool isSearching() const;
    qreal size() const;
    bool copies() const;
    void setCopies(bool copies);
    bool isSizing() const;
    bool showsMarks() const;
    void setShowsMarks(bool shows);
    Notice notice() const;

    Q_INVOKABLE void choose(int index);
    // Has none chosen, as something else is done to the photo.
    Q_INVOKABLE void leave();
    // From 1 to 100; the chosen spot has it once it is settled.
    Q_INVOKABLE void resize(qreal size);
    Q_INVOKABLE void settleSize();
    // The chosen one; `goesOn` has the one after it chosen.
    Q_INVOKABLE void remove(bool goesOn);
    // Moves what the chosen spot shows by a key.
    Q_INVOKABLE void nudge(int right, int down, bool far);
    // Takes back what was set last while something is being looked for it. Whether there was something.
    Q_INVOKABLE bool dropLast();

    Q_INVOKABLE SpotTool::Under under(QPointF at) const;
    // Whether there is something to take hold of or a spot can begin.
    Q_INVOKABLE bool press(QPointF at);
    Q_INVOKABLE void goTo(QPointF at);
    // `keeps` unless the pointer was taken away.
    Q_INVOKABLE void release(bool keeps);
    // How large the chosen or the next spot is there.
    Q_INVOKABLE qreal radiusAt(QPointF at) const;

signals:
    void changed();
    void searchingChanged();

private:
    // How close to a mark the pointer takes it.
    static constexpr qreal kReach = 10;

    // Changes the settings by the tool and tells of it.
    template<typename Change>
    void change(Change make)
    {
        if (m_editor)
            m_editor->change([&](elea::bridge::Editor &editor) { make(*m_tool, editor); });
    }
    void forget();
    void follow();
    // Lays what is to be seen out on the screen, once for all marks that read it.
    void lay();
    void search();

    QPointer<PhotoEditor> m_editor;
    rust::Box<elea::bridge::SpotTool> m_tool;
    elea::bridge::SpotMarks m_found;
    QVariantList m_marks;
    QList<QPolygonF> m_outline;
    QList<QPolygonF> m_sourceOutline;
    QVariantList m_searched;
    QVariantList m_drawn;
    bool m_active = false;
    qreal m_scaling = 0;
    // Whether a worker is at something.
    bool m_busy = false;
    bool m_searching = false;
};
