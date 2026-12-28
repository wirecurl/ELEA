#pragma once

#include "photoeditor.h"

#include <QObject>
#include <QPointF>
#include <QPointer>
#include <QtQml/qqmlregistration.h>

// One number of the light and colour, the perspective or a mask in an editor, for a slider and a field. Before it is given
// an editor it is neutral.
class EditAmount : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoEditor *editor READ editor WRITE setEditor NOTIFY editorChanged)
    Q_PROPERTY(Setting setting MEMBER m_setting NOTIFY changed)
    // Which of the colour ranges, in the order of their hues from red, or of the tones: dark, middle, light and all.
    Q_PROPERTY(int index MEMBER m_index NOTIFY changed)
    // The place of the mask that adds to the setting, or whose own it is; -1 for the photo itself.
    Q_PROPERTY(int mask MEMBER m_mask NOTIFY changed)
    Q_PROPERTY(qreal value READ value NOTIFY changed)
    Q_PROPERTY(qreal least READ least NOTIFY changed)
    Q_PROPERTY(qreal greatest READ greatest NOTIFY changed)
    // Where it changes nothing.
    Q_PROPERTY(qreal neutral READ neutral NOTIFY changed)

public:
    enum class Setting {
        Exposure,
        Contrast,
        Highlights,
        Shadows,
        Whites,
        Blacks,
        EvenLight,
        Temperature,
        Tint,
        Vibrance,
        Saturation,
        Texture,
        Clarity,
        Dehaze,
        Sharpness,
        SharpnessRadius,
        SharpnessProtection,
        Noise,
        ColorNoise,
        Vignette,
        VignetteMidpoint,
        VignetteFeather,
        VignetteRoundness,
        Grain,
        GrainSize,
        GrainRoughness,
        RangeHue,
        RangeSaturation,
        RangeLuminance,
        ToneHue,
        ToneSaturation,
        ToneLuminance,
        Balance,
        Blending,
        // Of the look or preset.
        Strength,
        // Of the perspective, as the photo is shown.
        TiltVertical,
        TiltHorizontal,
        // Of the circle of a mask.
        MaskFeather
    };
    Q_ENUM(Setting)

    using QObject::QObject;

    PhotoEditor *editor() const;
    void setEditor(PhotoEditor *editor);
    qreal value() const;
    qreal least() const;
    qreal greatest() const;
    qreal neutral() const;

    // Values set one after another are one step until the editor settles.
    Q_INVOKABLE void set(qreal value);
    // Sets it back to neutral as a step of its own.
    Q_INVOKABLE void reset();

signals:
    void editorChanged();
    void changed();

private:
    elea::bridge::Limits limits() const;

    QPointer<PhotoEditor> m_editor;
    Setting m_setting = Setting::Exposure;
    int m_index = 0;
    int m_mask = -1;
};

// A tone curve in an editor. What goes in and what comes out are 0 to 255.
class EditCurve : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoEditor *editor READ editor WRITE setEditor NOTIFY editorChanged)
    Q_PROPERTY(Channel channel MEMBER m_channel NOTIFY changed)
    Q_PROPERTY(QList<QPointF> points READ points NOTIFY changed)
    // How many points there are; at least the two ends.
    Q_PROPERTY(int count READ count NOTIFY changed)
    // The curve in points close enough to be joined by straight lines.
    Q_PROPERTY(QList<QPointF> line READ line NOTIFY changed)

public:
    enum class Channel { All, Red, Green, Blue };
    Q_ENUM(Channel)

    using QObject::QObject;

    PhotoEditor *editor() const;
    void setEditor(PhotoEditor *editor);
    QList<QPointF> points() const;
    int count() const;
    QList<QPointF> line() const;

    // As far as the neighbours of the point leave room.
    Q_INVOKABLE void move(int index, qreal x, qreal y);
    // The index of the new point; -1 when there is no room for it.
    Q_INVOKABLE int add(qreal x, qreal y);
    // Adds one on the curve in the middle of the widest gap.
    Q_INVOKABLE int split();
    // Those at the ends stay.
    Q_INVOKABLE void remove(int index);

signals:
    void editorChanged();
    void changed();

private:
    elea::bridge::CurveChannel channel() const;

    QPointer<PhotoEditor> m_editor;
    Channel m_channel = Channel::All;
};
