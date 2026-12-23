#pragma once

#include "photolibrary.h"

#include <QObject>
#include <QPointer>
#include <QRectF>
#include <QSizeF>
#include <QtQml/qqmlregistration.h>

// One photo being turned and cropped, with every step since it was opened to go back and forth between. The crop is in
// pixels of the photo after its quarter turns, as the frame is.
class PhotoEditor : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    // QML takes in the enums of PhotoLibrary with its properties here, whose value names clash without their enum.
    Q_CLASSINFO("RegisterEnumClassesUnscoped", "false")
    Q_PROPERTY(PhotoLibrary *library MEMBER m_library)
    // -1 for none. Another one is opened in the background.
    Q_PROPERTY(qint64 key READ key WRITE setKey NOTIFY opened)
    Q_PROPERTY(Status status READ status NOTIFY opened)
    // Why the photo could not be opened; meaningful when the status is Failed.
    Q_PROPERTY(PhotoLibrary::Problem problem READ problem NOTIFY opened)
    // The picture to draw the edit on and the photo without any, for Images. They stay the same until another photo is
    // opened.
    Q_PROPERTY(QString picture READ picture NOTIFY opened)
    Q_PROPERTY(QString original READ original NOTIFY opened)
    // Whether that shows the light and colour of the photo; an imported look may be out of reach.
    Q_PROPERTY(bool developed READ isDeveloped NOTIFY opened)
    // Of the photo as displayed, before the edit.
    Q_PROPERTY(QSizeF photo READ photo NOTIFY changed)
    Q_PROPERTY(bool mirrored READ isMirrored NOTIFY changed)
    // Clockwise in degrees, the quarter turns and the straightening.
    Q_PROPERTY(qreal turned READ turned NOTIFY changed)
    Q_PROPERTY(qreal straightened READ straightened NOTIFY changed)
    Q_PROPERTY(QSizeF frame READ frame NOTIFY changed)
    Q_PROPERTY(QRectF crop READ crop NOTIFY changed)
    // The whole pixels the server will cut out.
    Q_PROPERTY(QSize pixels READ pixels NOTIFY changed)
    Q_PROPERTY(Ratio ratio READ ratio NOTIFY changed)
    Q_PROPERTY(bool upright READ isUpright NOTIFY changed)
    // Whether the ratio has a longer side.
    Q_PROPERTY(bool hasOrientation READ hasOrientation NOTIFY changed)
    // Whether the photo is neither turned nor cropped.
    Q_PROPERTY(bool plain READ isPlain NOTIFY changed)
    // Whether closing would lose something.
    Q_PROPERTY(bool unsaved READ isUnsaved NOTIFY changed)
    Q_PROPERTY(bool canUndo READ canUndo NOTIFY changed)
    Q_PROPERTY(bool canRedo READ canRedo NOTIFY changed)

public:
    enum class Status { Closed, Loading, Ready, Failed };
    Q_ENUM(Status)

    // Original is that of the photo.
    enum class Ratio { Free, Original, Square, FourToThree, ThreeToTwo, SixteenToNine };
    Q_ENUM(Ratio)

    explicit PhotoEditor(QObject *parent = nullptr);

    qint64 key() const;
    void setKey(qint64 key);
    Status status() const;
    PhotoLibrary::Problem problem() const;
    QString picture() const;
    QString original() const;
    bool isDeveloped() const;
    QSizeF photo() const;
    bool isMirrored() const;
    qreal turned() const;
    qreal straightened() const;
    QSizeF frame() const;
    QRectF crop() const;
    QSize pixels() const;
    Ratio ratio() const;
    bool isUpright() const;
    bool hasOrientation() const;
    bool isPlain() const;
    bool isUnsaved() const;
    bool canUndo() const;
    bool canRedo() const;

    Q_INVOKABLE void turn(int quarters);
    Q_INVOKABLE void mirror();
    // By degrees, or as far towards it as the photo is large enough for.
    Q_INVOKABLE void straighten(qreal degrees);
    // Whether the photo is large enough to be cut to a ratio.
    Q_INVOKABLE bool takesRatio(PhotoEditor::Ratio ratio) const;
    Q_INVOKABLE void setRatio(PhotoEditor::Ratio ratio);
    Q_INVOKABLE void setUpright(bool upright);
    // Takes hold of the crop as it is, for drag().
    Q_INVOKABLE void grab();
    // Drags the side or corner of the crop at sideX and sideY, -1 for its left or top, 1 for its right or bottom and 0
    // for neither, or all of it, by pixels of the photo since grab().
    Q_INVOKABLE void drag(int sideX, int sideY, qreal x, qreal y);
    // The end of a drag or of a key press; what follows soon still belongs to the same step.
    Q_INVOKABLE void settle();
    // Takes turn and crop away; light and colour stay.
    Q_INVOKABLE void reset();
    Q_INVOKABLE void undo();
    Q_INVOKABLE void redo();
    // {count, undo, plain}: the first two as Library.turn() returns them, count being 0 when there was nothing to save,
    // and whether the photo shows as its file is by now; undefined when it failed, which the library tells.
    Q_INVOKABLE QVariant save();

    // Shows what the library opened.
    void setResult(elea::bridge::OpenedEditor opened);

signals:
    void opened();
    void changed();

private:
    void setState();

    QPointer<PhotoLibrary> m_library;
    qint64 m_key = -1;
    // Skips a photo that was closed while it was opened.
    quint64 m_generation = 0;
    Status m_status = Status::Closed;
    PhotoLibrary::Problem m_problem = PhotoLibrary::Problem::None;
    QString m_picture;
    QString m_original;
    bool m_developed = true;
    rust::Box<elea::bridge::Editor> m_editor;
    elea::bridge::EditorState m_state;
};
