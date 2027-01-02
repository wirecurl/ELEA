#pragma once

#include "helddown.h"
#include "photoeditor.h"

#include <QColor>
#include <QImage>
#include <QList>
#include <QObject>
#include <QPointF>
#include <QPointer>
#include <QQuickItem>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

#include <array>
#include <cstdint>
#include <memory>
#include <optional>
#include <variant>
#include <vector>

// What an editor does with the masks of its photo: which of them and of their shapes is chosen, what of it is held and how the brush paints.
// Points are in pixels of the frame of the editor.
class MaskTool : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    // As in PhotoEditor.
    Q_CLASSINFO("RegisterEnumClassesUnscoped", "false")
    Q_PROPERTY(PhotoEditor *editor READ editor WRITE setEditor NOTIFY changed)
    // Whether the masks are what is edited.
    Q_PROPERTY(bool active READ isActive WRITE setActive NOTIFY changed)
    // {kind, number} of each mask, also of one that has yet to begin.
    Q_PROPERTY(QVariantList names READ names NOTIFY changed)
    // Which mask is chosen, the one after the last while a stroke is to begin that; -1 without any.
    Q_PROPERTY(int chosen READ chosen NOTIFY changed)
    Q_PROPERTY(bool begins READ begins NOTIFY changed)
    Q_PROPERTY(bool canAdd READ canAdd NOTIFY changed)
    // What is in the way of a further mask, of a further shape of the chosen one and of a copy of that.
    Q_PROPERTY(Full full READ full NOTIFY changed)
    Q_PROPERTY(Full shapesFull READ shapesFull NOTIFY changed)
    Q_PROPERTY(Full copyFull READ copyFull NOTIFY changed)
    // The first two for one of the subject, for one of the sky, and for one of a person. That there is room for somebody
    // does not mean for each of them.
    Q_PROPERTY(Full subjectFull READ subjectFull NOTIFY changed)
    Q_PROPERTY(Full subjectShapesFull READ subjectShapesFull NOTIFY changed)
    Q_PROPERTY(Full skyFull READ skyFull NOTIFY changed)
    Q_PROPERTY(Full skyShapesFull READ skyShapesFull NOTIFY changed)
    Q_PROPERTY(Full personFull READ personFull NOTIFY changed)
    Q_PROPERTY(Full personShapesFull READ personShapesFull NOTIFY changed)
    Q_PROPERTY(int most READ most CONSTANT)
    Q_PROPERTY(int mostOfMask READ mostOfMask CONSTANT)
    Q_PROPERTY(int mostShapes READ mostShapes CONSTANT)
    // Whether masks can be of the subject of the photo or of its sky at once, as that was found already.
    Q_PROPERTY(bool knowsSubject READ knowsSubject NOTIFY changed)
    Q_PROPERTY(bool knowsSky READ knowsSky NOTIFY changed)
    // Whether further shapes of the chosen mask can be of a person at once, as it is of one already.
    Q_PROPERTY(bool knowsPerson READ knowsPerson NOTIFY changed)
    // Whether one of `persons` is to be chosen, which choosePerson() does and stopSearch() gives up, and whether it is
    // for everything but them.
    Q_PROPERTY(bool choosing READ isChoosing NOTIFY searchChanged)
    Q_PROPERTY(bool choosesAround READ choosesAround NOTIFY searchChanged)
    // {person, letter, free, across, cut, marked, mark} of each, from left to right as the photo lies: what PersonLayer
    // calls them, whether they can be chosen, where they are between its left and its right from 0 to 1, what a small
    // picture shows of them, and a point on them unless they are nowhere.
    Q_PROPERTY(QVariantList persons READ persons NOTIFY changed)
    // Of these pictures, width by height.
    Q_PROPERTY(qreal cutAspect READ cutAspect CONSTANT)
    // How the search for one of them went, and whether it was for the Sky, a Person or else the Subject. A problem tells why
    // it Failed, and a full why there is NoRoom for what it found.
    Q_PROPERTY(Search search READ search NOTIFY searchChanged)
    Q_PROPERTY(Kind sought READ sought NOTIFY searchChanged)
    Q_PROPERTY(PhotoLibrary::Problem searchProblem READ searchProblem NOTIFY searchChanged)
    Q_PROPERTY(Full searchFull READ searchFull NOTIFY searchChanged)
    // {kind, joining, number, around} of each shape of the chosen mask, also of one that has yet to begin. The first has
    // nothing to join, and a number of 0 is none.
    Q_PROPERTY(QVariantList shapes READ shapes NOTIFY changed)
    // Which of them is chosen, and whether a stroke is to begin it.
    Q_PROPERTY(int shape READ shape NOTIFY changed)
    Q_PROPERTY(bool beginsShape READ beginsShape NOTIFY changed)
    // Of the chosen shape; meaningful when there is one and it has begun.
    Q_PROPERTY(Kind kind READ kind NOTIFY changed)
    Q_PROPERTY(Joining joining READ joining WRITE setJoining NOTIFY changed)
    // How softly its circle ends, from 0 to 100.
    Q_PROPERTY(qreal feather READ feather WRITE setFeather NOTIFY changed)
    // Of the chosen mask.
    Q_PROPERTY(bool inverted READ isInverted NOTIFY changed)
    Q_PROPERTY(qreal low READ low NOTIFY changed)
    Q_PROPERTY(qreal high READ high NOTIFY changed)
    // Whether it is everywhere but there, and the same for its colour.
    Q_PROPERTY(bool butRange READ isButRange WRITE setButRange NOTIFY changed)
    Q_PROPERTY(bool butColour READ isButColour WRITE setButColour NOTIFY changed)
    // Whether it is only where the photo has a colour, what that looks like, and how different others may be: from 0 to
    // 100, and at first as `usualTolerance` has it.
    Q_PROPERTY(bool hasColour READ hasColour NOTIFY changed)
    Q_PROPERTY(QColor colour READ colour NOTIFY changed)
    Q_PROPERTY(qreal tolerance READ tolerance WRITE setTolerance NOTIFY changed)
    Q_PROPERTY(qreal usualTolerance READ usualTolerance CONSTANT)
    // Clockwise in degrees.
    Q_PROPERTY(qreal angle READ angle NOTIFY changed)
    // The points of a shape that can be held, as elea::bridge::MaskOutline has them, and its lines.
    Q_PROPERTY(QList<QPointF> grips READ grips NOTIFY changed)
    Q_PROPERTY(QList<QPointF> lines READ lines NOTIFY changed)
    // The lines of the other shapes of the mask, each of points.
    Q_PROPERTY(QVariantList otherLines READ otherLines NOTIFY changed)
    // Whether the brush has the pointer over the photo.
    Q_PROPERTY(bool painting READ isPainting WRITE setPainting NOTIFY changed)
    Q_PROPERTY(qreal brushSize READ brushSize WRITE setBrushSize NOTIFY changed)
    Q_PROPERTY(qreal softness READ softness WRITE setSoftness NOTIFY changed)
    Q_PROPERTY(bool erasing READ isErasing WRITE setErasing NOTIFY changed)
    // Whether the shape has room for a further stroke.
    Q_PROPERTY(bool takesStroke READ takesStroke NOTIFY changed)
    // Whether the user wants to see where the mask is. It also shows for as long as that is being changed.
    Q_PROPERTY(bool showsArea READ showsArea WRITE setShowsArea NOTIFY changed)
    Q_PROPERTY(bool reshaping READ isReshaping WRITE setReshaping NOTIFY changed)

public:
    // Background is all around the subject, and AroundSky, AroundPerson and AroundEveryone everything but the sky, but one
    // person and but all of them. Masks of everyone come from other apps: none is made here.
    enum class Kind { Gradient, Circle, Brush, Subject, Background, Sky, AroundSky, Person, AroundPerson, Everyone, AroundEveryone };
    Q_ENUM(Kind)

    enum class Joining { Add, Subtract, Within };
    Q_ENUM(Joining)

    enum class Full { Nothing, Masks, Parts, Shapes, Subjects, OtherSubject };
    Q_ENUM(Full)

    enum class Grip { None, Whole, From, To, Width, Height, Edge, Turn };
    Q_ENUM(Grip)

    // None once something was found, but NoRoom when nothing can be of that any more. Alone is a person nobody is to be
    // told apart from, and Choosing that there are several.
    enum class Search { None, Running, NothingClear, Alone, Choosing, Failed, NoRoom };
    Q_ENUM(Search)

    static Full toFull(elea::bridge::MaskFull full);

    explicit MaskTool(QObject *parent = nullptr);
    ~MaskTool() override;

    PhotoEditor *editor() const;
    void setEditor(PhotoEditor *editor);
    bool isActive() const;
    void setActive(bool active);
    QVariantList names() const;
    int chosen() const;
    bool begins() const;
    bool canAdd() const;
    Full full() const;
    Full shapesFull() const;
    Full copyFull() const;
    Full subjectFull() const;
    Full subjectShapesFull() const;
    Full skyFull() const;
    Full skyShapesFull() const;
    Full personFull() const;
    Full personShapesFull() const;
    static int most();
    static int mostOfMask();
    static int mostShapes();
    bool knowsSubject() const;
    bool knowsSky() const;
    bool knowsPerson() const;
    bool isChoosing() const;
    bool choosesAround() const;
    QVariantList persons() const;
    static qreal cutAspect();
    Search search() const;
    Kind sought() const;
    PhotoLibrary::Problem searchProblem() const;
    Full searchFull() const;
    QVariantList shapes() const;
    int shape() const;
    bool beginsShape() const;
    Kind kind() const;
    Joining joining() const;
    void setJoining(MaskTool::Joining joining);
    qreal feather() const;
    void setFeather(qreal feather);
    bool isInverted() const;
    qreal low() const;
    qreal high() const;
    bool isButRange() const;
    void setButRange(bool isBut);
    bool isButColour() const;
    void setButColour(bool isBut);
    bool hasColour() const;
    QColor colour() const;
    qreal tolerance() const;
    void setTolerance(qreal tolerance);
    static qreal usualTolerance();
    qreal angle() const;
    QList<QPointF> grips() const;
    QList<QPointF> lines() const;
    QVariantList otherLines() const;
    bool isPainting() const;
    void setPainting(bool painting);
    qreal brushSize() const;
    void setBrushSize(qreal size);
    qreal softness() const;
    void setSoftness(qreal softness);
    bool isErasing() const;
    void setErasing(bool erasing);
    bool takesStroke() const;
    bool showsArea() const;
    void setShowsArea(bool shows);
    bool isReshaping() const;
    void setReshaping(bool reshaping);
    // Goes on with what the library found, unless nobody waits for it any more.
    void setAnswer(const PhotoLibrary::SubjectAnswer &answer);
    void setAnswer(const PhotoLibrary::PersonsAnswer &answer);
    // Null while nobody is to be chosen.
    PhotoLibrary::PersonsAnswer found() const;
    // Null when it is not to be seen.
    std::shared_ptr<const rust::Box<elea::bridge::MaskArea>> area() const;

    // One of the subject or the sky comes once that is found, and one of a person once they are chosen.
    Q_INVOKABLE void add(MaskTool::Kind kind);
    // Has the next stroke begin a mask.
    Q_INVOKABLE void beginBrush();
    // The same for a further shape of the chosen mask.
    Q_INVOKABLE void addShape(MaskTool::Kind kind, MaskTool::Joining joining);
    Q_INVOKABLE void beginShape(MaskTool::Joining joining);
    // Also puts away what is told of the last one.
    Q_INVOKABLE void stopSearch();
    // The same for one that is for a further shape, as the masks have other places now.
    Q_INVOKABLE void stopJoining();
    // Who of `persons` is at a point of the frame, by their index; -1 for nobody.
    Q_INVOKABLE int personAt(QPointF at) const;
    Q_INVOKABLE void choosePerson(int index);
    // Whether the user last pressed a key rather than the pointer, and is to see what has the focus.
    Q_INVOKABLE bool isByKeys() const;
    Q_INVOKABLE void choose(int index, int shape = 0);
    Q_INVOKABLE void duplicate();
    Q_INVOKABLE void remove();
    Q_INVOKABLE void invert();
    Q_INVOKABLE void invertShape();
    // All of the mask with the first one, which the others only change.
    Q_INVOKABLE void removeShape();
    // From 0 to 100; all of it is no range.
    Q_INVOKABLE void setRange(qreal low, qreal high);
    // Leaves the chosen mask only where the photo has the colour of what lies at a point of the frame.
    Q_INVOKABLE PhotoEditor::Picked pickColour(QPointF at);
    Q_INVOKABLE void clearColour();

    // What of the lines of the shape is within `reach` of a point.
    Q_INVOKABLE MaskTool::Grip lineAt(QPointF at, qreal reach) const;
    // Takes hold of a grip that is at `point`, or of a line, with the pointer at `at`.
    Q_INVOKABLE void grab(MaskTool::Grip grip, QPointF point, QPointF at);
    Q_INVOKABLE void grabLine(MaskTool::Grip grip, QPointF at);
    Q_INVOKABLE void drag(QPointF at);
    // The end of a drag, or of a key press that moved something.
    Q_INVOKABLE void release();
    Q_INVOKABLE void put(MaskTool::Grip grip, QPointF point);
    Q_INVOKABLE void turn(qreal degrees);

    // How wide the brush paints at a point, on a screen with `scaling` pixels for each of the photo.
    Q_INVOKABLE qreal radiusAt(QPointF at, qreal scaling) const;
    Q_INVOKABLE void beginStroke(QPointF at, qreal scaling);
    Q_INVOKABLE void goTo(QPointF at);
    Q_INVOKABLE void endStroke(bool keeps);

signals:
    void changed();
    void searchChanged();
    // The mask or the shape that the search was for is there.
    void subjectAdded();

private:
    static constexpr qreal kUsualBrush = 50;

    // What is added once what it is of is found: a mask, or with `joining` a further shape of one.
    struct Wanted
    {
        Kind kind;
        int mask;
        std::optional<Joining> joining;
    };

    // What the first stroke of a brush is to begin: a mask, or with `joining` a further shape of one.
    struct Begun
    {
        int mask;
        int shape;
        std::optional<Joining> joining;
    };

    bool has() const;
    void follow();
    void forget();
    void letGo();
    // What is in the way of it.
    Full fullFor(const Wanted &wanted) const;
    // Adds it or looks first for what it is of, unless something is in the way.
    void begin(const Wanted &wanted);
    // Whether it has to be looked for first, which is begun then.
    bool looksFor(const Wanted &wanted);
    void setSearch(Search search, PhotoLibrary::Problem problem = PhotoLibrary::Problem::None, Full full = Full::Nothing);
    void take();
    void finish(const elea::bridge::SubjectAnswer &answer);
    void finish(const PhotoLibrary::PersonsAnswer &answer);
    void addFound(const elea::bridge::FoundSubject &found, const Wanted &wanted);
    void addWanted(const Wanted &wanted);
    void goOnWith(int index, int shape = 0);
    elea::bridge::ShapePlace place() const;
    const elea::bridge::MaskSummary *summary() const;
    const elea::bridge::ShapeSummary *shapeSummary() const;
    elea::bridge::Brush brush() const;

    QPointer<PhotoEditor> m_editor;
    bool m_active = false;
    std::vector<elea::bridge::MaskSummary> m_masks;
    // Of the chosen one.
    std::vector<elea::bridge::ShapeSummary> m_shapes;
    elea::bridge::MaskRoom m_room{};
    QList<QPointF> m_grips;
    QList<QPointF> m_lines;
    QVariantList m_otherLines;
    // What the user picked, though it may be gone since.
    int m_picked = 0;
    int m_pickedShape = 0;
    std::optional<Begun> m_begun;
    // Unless the user says, a shape of strokes alone is painted, for want of anything else to do with it.
    std::optional<bool> m_paints;
    qreal m_size = kUsualBrush;
    qreal m_softness = kUsualBrush;
    bool m_erases = false;
    bool m_showsArea = false;
    bool m_reshaping = false;
    Grip m_held = Grip::None;
    // From the pointer to the point that is held.
    QPointF m_off;
    std::optional<rust::Box<elea::bridge::Stroke>> m_stroke;
    HeldDown m_down;
    Search m_search = Search::None;
    Kind m_sought = Kind::Subject;
    PhotoLibrary::Problem m_searchProblem = PhotoLibrary::Problem::None;
    Full m_searchFull = Full::Nothing;
    PhotoLibrary::SubjectSearch m_running;
    std::optional<Wanted> m_wanted;
    // Until nothing is held.
    std::variant<std::monostate, PhotoLibrary::SubjectAnswer, PhotoLibrary::PersonsAnswer> m_answer;
    PhotoLibrary::PersonsAnswer m_persons;
    std::vector<elea::bridge::PlacedPerson> m_placed;
};

// A tint over all of the photo.
class TintLayer : public QQuickItem
{
    Q_OBJECT
    QML_ANONYMOUS
    Q_PROPERTY(QColor color MEMBER m_color NOTIFY colorChanged)
    // Whether there is something to be seen.
    Q_PROPERTY(bool shown READ isShown NOTIFY shownChanged)

public:
    bool isShown() const;
    QImage picture() const;

signals:
    void colorChanged();
    void shownChanged();

protected:
    explicit TintLayer(QQuickItem *parent);

    QSGNode *updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *data) override;
    std::array<std::uint8_t, 4> channels() const;
    void show(const QImage &picture);

private:
    QColor m_color;
    QImage m_picture;
};

// Where the chosen mask is, over all of the photo.
class MaskAreaLayer : public TintLayer
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(MaskTool *tool READ tool WRITE setTool NOTIFY toolChanged)

public:
    explicit MaskAreaLayer(QQuickItem *parent = nullptr);

    MaskTool *tool() const;
    void setTool(MaskTool *tool);

signals:
    void toolChanged();

private:
    using Area = std::shared_ptr<const rust::Box<elea::bridge::MaskArea>>;

    void follow();
    void draw();

    QPointer<MaskTool> m_tool;
    // What is to be seen; the picture may still be of the one before.
    Area m_area;
    std::shared_ptr<const rust::Box<elea::bridge::Darkroom>> m_room;
    bool m_busy = false;
    bool m_stale = false;
};

// Where one of the persons is who can be chosen.
class PersonLayer : public TintLayer
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(MaskTool *tool MEMBER m_tool NOTIFY toolChanged)
    // As MaskTool::persons names them.
    Q_PROPERTY(int person MEMBER m_person NOTIFY personChanged)

public:
    explicit PersonLayer(QQuickItem *parent = nullptr);

    void componentComplete() override;

signals:
    void toolChanged();
    void personChanged();

private:
    void draw();

    QPointer<MaskTool> m_tool;
    int m_person = -1;
};
