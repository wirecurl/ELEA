import QtQuick
import QtQuick.Layouts
import Elea

// A number with its name, a slider and a field. A double click on the name or the slider sets it back, and so does Delete
// on the slider.
RowLayout {
    id: root

    required property string label
    // What it is now, which whoever holds it changes when told that it moved.
    required property real value
    required property real least
    required property real greatest
    // Where it changes nothing.
    required property real neutral
    property real step: 1
    // How many digits the field has behind the point.
    readonly property int digits: root.step >= 1 ? 0 : root.step >= 0.1 ? 1 : 2
    // Whether the slider is.
    readonly property alias held: slider.pressed
    property alias track: slider.track
    property real labelWidth: 112
    // What belongs to it, beside its name.
    property alias beside: name.data

    signal moved(real value)
    // It was let go of, or moved by a key.
    signal settled()

    function reset() {
        root.moved(root.neutral)
        root.settled()
    }

    // Has whoever drags it do so no longer.
    function letGo() {
        if (!slider.pressed)
            return
        slider.enabled = false
        slider.enabled = true
    }

    spacing: 10

    RowLayout {
        id: name
        Layout.preferredWidth: root.labelWidth
        Layout.fillWidth: false
        spacing: 0

        AppLabel {
            Layout.fillWidth: true
            text: root.label
            elide: Text.ElideRight
            color: enabled ? Theme.text : Theme.tertiaryText
            font.pixelSize: 14
            // The controls beside it have the name.
            Accessible.ignored: true

            TapHandler { onDoubleTapped: root.reset() }
        }
    }
    AppSlider {
        id: slider
        objectName: "slider"

        function follow() {
            slider.value = Qt.binding(() => root.value)
        }

        Layout.fillWidth: true
        from: root.least
        to: root.greatest
        stepSize: root.step
        neutral: root.neutral
        value: root.value
        opacity: enabled ? 1 : 0.4
        Accessible.name: root.label
        onMoved: {
            root.moved(slider.value)
            slider.follow()
            if (!slider.pressed)
                root.settled()
        }
        onPressedChanged: if (!slider.pressed) root.settled()

        // After the slider let go, which would set it to where the pointer is.
        TapHandler { onDoubleTapped: Qt.callLater(root.reset) }

        Keys.onPressed: event => {
            const forward = event.key === Qt.Key_Right || event.key === Qt.Key_Up
            const back = event.key === Qt.Key_Left || event.key === Qt.Key_Down
            if (event.key === Qt.Key_Delete || event.key === Qt.Key_Backspace) {
                root.reset()
            } else if ((forward || back) && event.modifiers & Qt.ShiftModifier) {
                root.moved(root.value + (forward ? 10 : -10) * root.step)
                root.settled()
            } else {
                event.accepted = false
                return
            }
            event.accepted = true
        }
    }
    AmountField {
        id: field
        objectName: "field"

        function follow() {
            field.value = Qt.binding(() => Math.round(root.value * field.parts))
        }

        Layout.preferredWidth: 54
        leftPadding: 6
        rightPadding: 8
        parts: Math.pow(10, root.digits)
        from: root.least * field.parts
        to: root.greatest * field.parts
        stepSize: root.step * field.parts
        value: Math.round(root.value * field.parts)
        textFromValue: (value, locale) => {
            const digits = field.parts > 1 && value % field.parts !== 0 ? root.digits : 0
            const text = Number(value / field.parts).toLocaleString(locale, "f", digits)
            return root.least < 0 && value > 0 ? "+" + text : text
        }
        // An emptied field sets it back.
        valueFromText: (text, locale) => text.trim() === "" ? Math.round(root.neutral * field.parts)
                                                            : field.read(text, locale, root.value)
        validator: RegularExpressionValidator { regularExpression: /[-+−]?\d{0,3}([.,]\d{0,2})?/ }
        up.indicator: null
        down.indicator: null
        Accessible.name: root.label
        onValueModified: {
            root.moved(field.value / field.parts)
            root.settled()
            // Changing it replaced the binding.
            field.follow()
        }
    }
}
