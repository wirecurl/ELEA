#include "editcontrols.h"

#include <algorithm>
#include <limits>

namespace {

using elea::bridge::CurveChannel;
using elea::bridge::LightSetting;

LightSetting toBridge(EditAmount::Setting setting)
{
    switch (setting) {
    case EditAmount::Setting::Exposure:
        return LightSetting::Exposure;
    case EditAmount::Setting::Contrast:
        return LightSetting::Contrast;
    case EditAmount::Setting::Highlights:
        return LightSetting::Highlights;
    case EditAmount::Setting::Shadows:
        return LightSetting::Shadows;
    case EditAmount::Setting::Whites:
        return LightSetting::Whites;
    case EditAmount::Setting::Blacks:
        return LightSetting::Blacks;
    case EditAmount::Setting::EvenLight:
        return LightSetting::EvenLight;
    case EditAmount::Setting::Temperature:
        return LightSetting::Temperature;
    case EditAmount::Setting::Tint:
        return LightSetting::Tint;
    case EditAmount::Setting::Vibrance:
        return LightSetting::Vibrance;
    case EditAmount::Setting::Saturation:
        return LightSetting::Saturation;
    case EditAmount::Setting::Texture:
        return LightSetting::Texture;
    case EditAmount::Setting::Clarity:
        return LightSetting::Clarity;
    case EditAmount::Setting::Dehaze:
        return LightSetting::Dehaze;
    case EditAmount::Setting::Sharpness:
        return LightSetting::Sharpness;
    case EditAmount::Setting::SharpnessRadius:
        return LightSetting::SharpnessRadius;
    case EditAmount::Setting::SharpnessProtection:
        return LightSetting::SharpnessProtection;
    case EditAmount::Setting::Noise:
        return LightSetting::Noise;
    case EditAmount::Setting::ColorNoise:
        return LightSetting::ColorNoise;
    case EditAmount::Setting::Vignette:
        return LightSetting::Vignette;
    case EditAmount::Setting::VignetteMidpoint:
        return LightSetting::VignetteMidpoint;
    case EditAmount::Setting::VignetteFeather:
        return LightSetting::VignetteFeather;
    case EditAmount::Setting::VignetteRoundness:
        return LightSetting::VignetteRoundness;
    case EditAmount::Setting::Grain:
        return LightSetting::Grain;
    case EditAmount::Setting::GrainSize:
        return LightSetting::GrainSize;
    case EditAmount::Setting::GrainRoughness:
        return LightSetting::GrainRoughness;
    case EditAmount::Setting::RangeHue:
        return LightSetting::RangeHue;
    case EditAmount::Setting::RangeSaturation:
        return LightSetting::RangeSaturation;
    case EditAmount::Setting::RangeLuminance:
        return LightSetting::RangeLuminance;
    case EditAmount::Setting::ToneHue:
        return LightSetting::ToneHue;
    case EditAmount::Setting::ToneSaturation:
        return LightSetting::ToneSaturation;
    case EditAmount::Setting::ToneLuminance:
        return LightSetting::ToneLuminance;
    case EditAmount::Setting::Balance:
        return LightSetting::Balance;
    case EditAmount::Setting::Strength:
        return LightSetting::Strength;
    case EditAmount::Setting::TiltVertical:
        return LightSetting::TiltVertical;
    case EditAmount::Setting::TiltHorizontal:
        return LightSetting::TiltHorizontal;
    case EditAmount::Setting::MaskFeather:
        return LightSetting::MaskFeather;
    case EditAmount::Setting::Blending:
        break;
    }
    return LightSetting::Blending;
}

std::uint8_t toIndex(int index)
{
    return std::uint8_t(std::clamp(index, 0, int(std::numeric_limits<std::uint8_t>::max())));
}

QList<QPointF> toPoints(const rust::Vec<elea::bridge::Spot> &spots)
{
    QList<QPointF> points;
    points.reserve(qsizetype(spots.size()));
    for (const elea::bridge::Spot &spot : spots)
        points.append({spot.x, spot.y});
    return points;
}

// Has the control tell of the changes of another editor; false when it is the one it has.
template<typename Control>
bool follow(QPointer<PhotoEditor> &followed, PhotoEditor *editor, Control *control)
{
    if (followed == editor)
        return false;
    if (followed)
        followed->disconnect(control);
    followed = editor;
    if (editor)
        QObject::connect(editor, &PhotoEditor::changed, control, &Control::changed);
    return true;
}

} // namespace

PhotoEditor *EditAmount::editor() const
{
    return m_editor;
}

void EditAmount::setEditor(PhotoEditor *editor)
{
    if (!follow(m_editor, editor, this))
        return;
    emit editorChanged();
    emit changed();
}

elea::bridge::Limits EditAmount::limits() const
{
    return elea::bridge::limits(toBridge(m_setting));
}

qreal EditAmount::value() const
{
    if (!m_editor)
        return neutral();
    return m_mask < 0 ? m_editor->settings().amount(toBridge(m_setting), toIndex(m_index))
                      : m_editor->settings().mask_amount(std::uint32_t(m_mask), toBridge(m_setting));
}

qreal EditAmount::least() const
{
    return limits().least;
}

qreal EditAmount::greatest() const
{
    return limits().greatest;
}

qreal EditAmount::neutral() const
{
    return limits().neutral;
}

void EditAmount::set(qreal value)
{
    if (!m_editor)
        return;
    m_editor->change([&](elea::bridge::Editor &editor) {
        if (m_mask < 0)
            editor.set_amount(toBridge(m_setting), toIndex(m_index), value);
        else
            editor.set_mask_amount(std::uint32_t(m_mask), toBridge(m_setting), value);
    });
}

void EditAmount::reset()
{
    set(neutral());
    if (m_editor)
        m_editor->settle();
}

PhotoEditor *EditCurve::editor() const
{
    return m_editor;
}

void EditCurve::setEditor(PhotoEditor *editor)
{
    if (!follow(m_editor, editor, this))
        return;
    emit editorChanged();
    emit changed();
}

CurveChannel EditCurve::channel() const
{
    switch (m_channel) {
    case Channel::Red:
        return CurveChannel::Red;
    case Channel::Green:
        return CurveChannel::Green;
    case Channel::Blue:
        return CurveChannel::Blue;
    case Channel::All:
        break;
    }
    return CurveChannel::All;
}

QList<QPointF> EditCurve::points() const
{
    return m_editor ? toPoints(m_editor->settings().curve(channel())) : QList<QPointF>();
}

int EditCurve::count() const
{
    return int(points().size());
}

QList<QPointF> EditCurve::line() const
{
    return m_editor ? toPoints(m_editor->settings().curve_line(channel())) : QList<QPointF>();
}

void EditCurve::move(int index, qreal x, qreal y)
{
    if (m_editor)
        m_editor->change([&](elea::bridge::Editor &editor) { editor.move_point(channel(), toIndex(index), x, y); });
}

int EditCurve::add(qreal x, qreal y)
{
    return m_editor ? m_editor->change([&](elea::bridge::Editor &editor) { return editor.add_point(channel(), x, y); })
                    : -1;
}

int EditCurve::split()
{
    return m_editor ? m_editor->change([&](elea::bridge::Editor &editor) { return editor.split_curve(channel()); }) : -1;
}

void EditCurve::remove(int index)
{
    if (m_editor)
        m_editor->change([&](elea::bridge::Editor &editor) { editor.remove_point(channel(), toIndex(index)); });
}
