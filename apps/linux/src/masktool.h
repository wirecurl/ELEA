#pragma once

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

#include <memory>
#include <optional>
#include <vector>

// What an editor does with the masks of its photo: which of them is chosen, what of it is held and how the brush paints.
// Points are in pixels of the frame of the editor.
class MaskTool : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoEditor *editor READ editor WRITE setEditor NOTIFY changed)
    // Whether the masks are what is edited.
    Q_PROPERTY(bool active READ isActive WRITE setActive NOTIFY changed)
    // {kind, number} of each mask, also of one that has yet to begin.
    Q_PROPERTY(QVariantList names READ names NOTIFY changed)
    // Which mask is chosen, the one after the last while a stroke is to begin that; -1 without any.
    Q_PROPERTY(int chosen READ chosen NOTIFY changed)
    Q_PROPERTY(bool begins READ begins NOTIFY changed)
    Q_PROPERTY(bool canAdd READ canAdd NOTIFY changed)
    Q_PROPERTY(int most READ most CONSTANT)
    // Of the chosen mask; meaningful when there is one and it has begun.
    Q_PROPERTY(Kind kind READ kind NOTIFY changed)
    Q_PROPERTY(bool inverted READ isInverted NOTIFY changed)
    Q_PROPERTY(qreal low READ low NOTIFY changed)
    Q_PROPERTY(qreal high READ high NOTIFY changed)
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
    // Whether the brush has the pointer over the photo.
    Q_PROPERTY(bool painting READ isPainting WRITE setPainting NOTIFY changed)
    Q_PROPERTY(qreal brushSize READ brushSize WRITE setBrushSize NOTIFY changed)
    Q_PROPERTY(qreal softness READ softness WRITE setSoftness NOTIFY changed)
    Q_PROPERTY(bool erasing READ isErasing WRITE setErasing NOTIFY changed)
    // Whether the mask has room for a further stroke.
    Q_PROPERTY(bool takesStroke READ takesStroke NOTIFY changed)
    // Whether the user wants to see where the mask is. It also shows for as long as that is being changed.
    Q_PROPERTY(bool showsArea READ showsArea WRITE setShowsArea NOTIFY changed)
    Q_PROPERTY(bool reshaping READ isReshaping WRITE setReshaping NOTIFY changed)

public:
    enum class Kind { Gradient, Circle, Brush };
    Q_ENUM(Kind)

    enum class Grip { None, Whole, From, To, Width, Height, Edge, Turn };
    Q_ENUM(Grip)

    using QObject::QObject;

    PhotoEditor *editor() const;
    void setEditor(PhotoEditor *editor);
    bool isActive() const;
    void setActive(bool active);
    QVariantList names() const;
    int chosen() const;
    bool begins() const;
    bool canAdd() const;
    static int most();
    Kind kind() const;
    bool isInverted() const;
    qreal low() const;
    qreal high() const;
    bool hasColour() const;
    QColor colour() const;
    qreal tolerance() const;
    void setTolerance(qreal tolerance);
    static qreal usualTolerance();
    qreal angle() const;
    QList<QPointF> grips() const;
    QList<QPointF> lines() const;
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
    // Null when it is not to be seen.
    std::shared_ptr<const rust::Box<elea::bridge::MaskArea>> area() const;

    Q_INVOKABLE void add(MaskTool::Kind kind);
    // Has the next stroke begin a mask.
    Q_INVOKABLE void beginBrush();
    Q_INVOKABLE void choose(int index);
    Q_INVOKABLE void duplicate();
    Q_INVOKABLE void remove();
    Q_INVOKABLE void invert();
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

private:
    static constexpr qreal kUsualBrush = 50;

    bool has() const;
    void follow();
    void forget();
    void letGo();
    void goOnWith(int index);
    elea::bridge::Brush brush() const;

    QPointer<PhotoEditor> m_editor;
    bool m_active = false;
    std::vector<elea::bridge::MaskSummary> m_masks;
    QList<QPointF> m_grips;
    QList<QPointF> m_lines;
    // What the user picked, though it may be gone since, and which mask the first stroke of a brush is to begin.
    int m_picked = 0;
    int m_begun = -1;
    // Unless the user says, a mask without a shape is painted, for want of anything else to do with it.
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
};

// Where the chosen mask is, over all of the photo.
class MaskAreaLayer : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(MaskTool *tool READ tool WRITE setTool NOTIFY toolChanged)
    Q_PROPERTY(QColor color MEMBER m_color NOTIFY colorChanged)
    // Whether there is something to be seen.
    Q_PROPERTY(bool shown READ isShown NOTIFY shownChanged)

public:
    explicit MaskAreaLayer(QQuickItem *parent = nullptr);

    MaskTool *tool() const;
    void setTool(MaskTool *tool);
    bool isShown() const;
    QImage picture() const;

signals:
    void toolChanged();
    void colorChanged();
    void shownChanged();

protected:
    QSGNode *updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *data) override;

private:
    using Area = std::shared_ptr<const rust::Box<elea::bridge::MaskArea>>;

    void follow();
    void draw();
    void show(const QImage &picture);

    QPointer<MaskTool> m_tool;
    QColor m_color;
    // What is to be seen, and the picture of it or of the one before.
    Area m_area;
    std::shared_ptr<const rust::Box<elea::bridge::Darkroom>> m_room;
    QImage m_picture;
    bool m_busy = false;
    bool m_stale = false;
};
