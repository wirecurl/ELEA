#pragma once

#include "fullpicture.h"
#include "photoeditor.h"

#include <QObject>
#include <QPointF>
#include <QPointer>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

// What an editor does with the red eyes of its photo: it finds the pupil that somebody points at on the workers and has it
// be red no more, moves the correction to another one and takes it back. Points are on the screen, from the corner of the
// frame.
class EyeTool : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoEditor *editor READ editor WRITE setEditor NOTIFY changed)
    // The photo of the editor without its edit, for pupils too small for its preview. Wanted while it `needsFile`.
    Q_PROPERTY(FullPicture *picture READ picture WRITE setPicture NOTIFY changed)
    // Whether eyes are what is edited. What was clicked is still found otherwise.
    Q_PROPERTY(bool active READ isActive WRITE setActive NOTIFY changed)
    // Pixels of the screen for each of the photo.
    Q_PROPERTY(qreal scaling READ scaling WRITE setScaling NOTIFY changed)
    Q_PROPERTY(int most READ most CONSTANT)
    // {seen, place, reach} of the ring around each eye: whether it is to be seen, its middle, and how far it is from that.
    Q_PROPERTY(QVariantList marks READ marks NOTIFY changed)
    // The same where pupils are being looked for.
    Q_PROPERTY(QVariantList searched READ searched NOTIFY changed)
    // -1 without any.
    Q_PROPERTY(int chosen READ chosen NOTIFY changed)
    // Whether something is being looked for that is to be part of the edit.
    Q_PROPERTY(bool searching READ isSearching NOTIFY searchingChanged)
    Q_PROPERTY(bool needsFile READ needsFile NOTIFY changed)
    Q_PROPERTY(bool showsMarks READ showsMarks WRITE setShowsMarks NOTIFY changed)
    Q_PROPERTY(Notice notice READ notice NOTIFY changed)

public:
    // What there is to say about what was done last: no pupil is there, or the photo takes no more.
    enum class Notice { Nothing, NoPupil, Full };
    Q_ENUM(Notice)

    // What a pointer would take hold of.
    enum class Under { Outside, Photo, Mark };
    Q_ENUM(Under)

    explicit EyeTool(QObject *parent = nullptr);

    PhotoEditor *editor() const;
    void setEditor(PhotoEditor *editor);
    FullPicture *picture() const;
    void setPicture(FullPicture *picture);
    bool isActive() const;
    void setActive(bool active);
    qreal scaling() const;
    void setScaling(qreal scaling);
    static int most();
    QVariantList marks() const;
    QVariantList searched() const;
    int chosen() const;
    bool isSearching() const;
    bool needsFile() const;
    bool showsMarks() const;
    void setShowsMarks(bool shows);
    Notice notice() const;

    Q_INVOKABLE void choose(int index);
    // Takes the correction of the chosen one back; `goesOn` has the one after it chosen.
    Q_INVOKABLE void remove(bool goesOn);
    // Takes back what was clicked last while it is being looked for. Whether there was something.
    Q_INVOKABLE bool dropLast();

    Q_INVOKABLE EyeTool::Under under(QPointF at) const;
    // Whether there is something to take hold of or a pupil could be.
    Q_INVOKABLE bool press(QPointF at);
    Q_INVOKABLE void goTo(QPointF at);
    // `keeps` unless the pointer was taken away.
    Q_INVOKABLE void release(bool keeps);

signals:
    void changed();
    void searchingChanged();

private:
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
    QPointer<FullPicture> m_picture;
    rust::Box<elea::bridge::EyeTool> m_tool;
    QVariantList m_marks;
    QVariantList m_searched;
    bool m_active = false;
    qreal m_scaling = 0;
    // Whether a worker is at something.
    bool m_busy = false;
    bool m_searching = false;
};
