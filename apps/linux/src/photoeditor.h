#pragma once

#include "darkroom.h"
#include "photolibrary.h"

#include <QList>
#include <QObject>
#include <QPointF>
#include <QPointer>
#include <QRectF>
#include <QSizeF>
#include <QTimer>
#include <QtQml/qqmlregistration.h>

#include <type_traits>

// One photo being edited, with every step since it was opened to go back and forth between. The crop is in pixels of the
// photo after its quarter turns, as the frame is.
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
    // The photo without its edit, for an Image. It stays the same until another one is opened.
    Q_PROPERTY(QString original READ original NOTIFY opened)
    // Shows the photo as it would be without its spots and with red eyes.
    Q_PROPERTY(bool unretouched READ isUnretouched WRITE setUnretouched NOTIFY unretouchedChanged)
    // Whether PhotoPreview shows all light and colour of the photo; an imported look may be out of reach.
    Q_PROPERTY(bool complete READ isComplete NOTIFY developed)
    // Whether it is drawn from in Display P3, as the server draws it.
    Q_PROPERTY(bool wide READ isWide NOTIFY developed)
    // Of the photo as displayed, before the edit.
    Q_PROPERTY(QSizeF photo READ photo NOTIFY changed)
    // From its pixels to where they show in the frame: mirrored, turned, straightened and in perspective.
    Q_PROPERTY(QMatrix4x4 placing READ placing NOTIFY changed)
    // Clockwise in degrees.
    Q_PROPERTY(qreal straightened READ straightened NOTIFY changed)
    Q_PROPERTY(QSizeF frame READ frame NOTIFY changed)
    Q_PROPERTY(QRectF crop READ crop NOTIFY changed)
    // The whole pixels the server will cut out.
    Q_PROPERTY(QSize pixels READ pixels NOTIFY changed)
    Q_PROPERTY(Ratio ratio READ ratio NOTIFY changed)
    Q_PROPERTY(bool upright READ isUpright NOTIFY changed)
    // Whether the ratio has a longer side.
    Q_PROPERTY(bool hasOrientation READ hasOrientation NOTIFY changed)
    // Whether there is anything to reset in these.
    Q_PROPERTY(bool curved READ isCurved NOTIFY changed)
    Q_PROPERTY(bool ranged READ isRanged NOTIFY changed)
    Q_PROPERTY(bool graded READ isGraded NOTIFY changed)
    // Whether this version knows all that light and colour do.
    Q_PROPERTY(bool colourKnown READ isColourKnown NOTIFY changed)
    // How much of the photo is how bright, for red, green and blue: as DevelopedPhoto has it.
    Q_PROPERTY(QList<QList<QPointF>> histogram READ histogram NOTIFY developed)
    // Whether the photo shows as its file is.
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

    // What came of levelling a photo: it shows, it was so already, or nothing in it tells.
    enum class Levelling { Changed, Level, Unclear };
    Q_ENUM(Levelling)

    // What came of making something in a photo grey: it is, or why nothing there can be; Beside where there is no photo.
    enum class Picked { Done, TooBright, TooDark, TooColourful, Beside };
    Q_ENUM(Picked)

    // What of a colour range there is to change.
    enum class ColourPart { Hue, Saturation, Luminance };
    Q_ENUM(ColourPart)

    // What is reset together.
    enum class Section { Curves, Ranges, Grading };
    Q_ENUM(Section)

    explicit PhotoEditor(QObject *parent = nullptr);

    PhotoLibrary *library() const;
    qint64 key() const;
    void setKey(qint64 key);
    Status status() const;
    PhotoLibrary::Problem problem() const;
    QString original() const;
    bool isUnretouched() const;
    void setUnretouched(bool unretouched);
    bool isComplete() const;
    bool isWide() const;
    QSizeF photo() const;
    QMatrix4x4 placing() const;
    qreal straightened() const;
    QSizeF frame() const;
    QRectF crop() const;
    QSize pixels() const;
    Ratio ratio() const;
    bool isUpright() const;
    bool hasOrientation() const;
    bool isCurved() const;
    bool isRanged() const;
    bool isGraded() const;
    bool isColourKnown() const;
    QList<QList<QPointF>> histogram() const;
    bool isPlain() const;
    bool isUnsaved() const;
    bool canUndo() const;
    bool canRedo() const;

    Q_INVOKABLE void turn(int quarters);
    Q_INVOKABLE void mirror();
    // By degrees, or as far towards it as the photo is large enough for.
    Q_INVOKABLE void straighten(qreal degrees);
    // Straightens and, if it tilts, tilts the photo in one step as the lines in it tell.
    Q_INVOKABLE PhotoEditor::Levelling level(bool tilts);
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
    // Sets the temperature and the tint in one step so that what lies at a point of the frame becomes grey.
    Q_INVOKABLE PhotoEditor::Picked pickWhite(QPointF at);
    // Takes hold of a part of the colour ranges that change what lies at a point of the frame, for moveAimed(). Their
    // indices, from the one that does so the most; none where there is no colour.
    Q_INVOKABLE QList<int> aim(QPointF at, PhotoEditor::ColourPart part);
    // Changes what is held by so much from what it was.
    Q_INVOKABLE void moveAimed(qreal by);
    Q_INVOKABLE void resetSection(PhotoEditor::Section section);
    // Keeps the light and colour for other photos, until the user signs out. Whether there is any.
    Q_INVOKABLE bool copyColour();
    // Whether something was copied.
    Q_INVOKABLE bool pasteColour();
    // Shows the photo as its file is.
    Q_INVOKABLE void reset();
    // Before the detail of the photo is changed for the first time.
    Q_INVOKABLE void expectDetail();
    Q_INVOKABLE void undo();
    Q_INVOKABLE void redo();
    // {count, undo, plain}: the first two as Library.turn() returns them, count being 0 when there was nothing to save,
    // and whether the photo shows as its file is by now; undefined when it failed, which the library tells.
    // With a name the photo is kept as that version, too, and with another one what it has shown so far.
    Q_INVOKABLE QVariant save(const QString &name = {}, const QString &earlier = {});

    // Shows what the library opened.
    void setResult(elea::bridge::OpenedEditor opened);
    // Goes on with what the library has of the photo in more colours. Without it nothing changes.
    void setWide(elea::bridge::WideRoom wide);
    // Goes on with what the server has of the light behind the photo.
    void setLight(elea::bridge::LightBehind behind);
    const elea::bridge::Editor &settings() const;
    static Picked toPicked(elea::bridge::Pick pick);
    // Changes the settings and tells of it.
    template<typename Change>
    auto change(Change make)
    {
        if constexpr (std::is_void_v<decltype(make(*m_editor))>) {
            make(*m_editor);
            setState();
        } else {
            auto result = make(*m_editor);
            setState();
            return result;
        }
    }
    // Lets masks be of what the server found in the photo, which changes nothing of it.
    void learn(const elea::bridge::FoundSubject &found);
    // The same for improvements. Masks ask whom they are of.
    void learn(const elea::bridge::FoundPersons &persons);
    // Where it is developed for a PhotoPreview.
    Darkroom *darkroom();

signals:
    void opened();
    // Its state is about to be sent as it is, whatever is still being looked for.
    void saving();
    void changed();
    // The settings, unlike changed() not also what else follows once the photo is developed.
    void edited();
    // Undone, redone or reset, which whoever holds something of it with the pointer did not count on.
    void leapt();
    void developed();
    void unretouchedChanged();

private:
    void develop();
    void setState();
    void askForWide();
    void askForLight();
    // Has the edits start from the light behind the photo, or no longer, as soon as the darkroom does.
    void followLight();

    QPointer<PhotoLibrary> m_library;
    qint64 m_key = -1;
    // Skips a photo that was closed while it was opened.
    quint64 m_generation = 0;
    Status m_status = Status::Closed;
    PhotoLibrary::Problem m_problem = PhotoLibrary::Problem::None;
    QString m_original;
    bool m_unretouched = false;
    Darkroom m_darkroom;
    QTimer m_askForWide;
    int m_wideTries = 0;
    QTimer m_askForLight;
    int m_lightTries = 0;
    // How often the server was out of reach since the photo was opened.
    size_t m_lightFailures = 0;
    rust::Box<elea::bridge::Editor> m_editor;
    elea::bridge::EditorState m_state;
};
