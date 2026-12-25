import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// A number of the light and colour with its name, a slider and a field. A double click on the name or the slider sets it
// back, and so does Delete on the slider.
RowLayout {
    id: root

    required property PhotoEditor editor
    required property int setting
    property int index: 0
    required property string label
    property real step: 1
    property alias track: slider.track
    property real labelWidth: 104
    // What belongs to it, beside its name.
    property alias beside: name.data

    spacing: 10

    EditAmount {
        id: amount
        editor: root.editor
        setting: root.setting
        index: root.index
    }

    RowLayout {
        id: name
        Layout.preferredWidth: root.labelWidth
        Layout.fillWidth: false
        spacing: 0

        Label {
            Layout.fillWidth: true
            text: root.label
            elide: Text.ElideRight
            color: enabled ? Theme.text : Theme.tertiaryText
            font.pixelSize: 14
            // The controls beside it have the name.
            Accessible.ignored: true

            TapHandler { onDoubleTapped: amount.reset() }
        }
    }
    AppSlider {
        id: slider
        objectName: "slider"

        function follow() {
            slider.value = Qt.binding(() => amount.value)
        }

        Layout.fillWidth: true
        from: amount.least
        to: amount.greatest
        stepSize: root.step
        neutral: amount.neutral
        value: amount.value
        opacity: enabled ? 1 : 0.4
        Accessible.name: root.label
        onMoved: {
            amount.set(slider.value)
            slider.follow()
            if (!slider.pressed)
                root.editor.settle()
        }
        onPressedChanged: if (!slider.pressed) root.editor.settle()

        // After the slider let go, which would set it to where the pointer is.
        TapHandler { onDoubleTapped: Qt.callLater(amount.reset) }

        Keys.onPressed: event => {
            const forward = event.key === Qt.Key_Right || event.key === Qt.Key_Up
            const back = event.key === Qt.Key_Left || event.key === Qt.Key_Down
            if (event.key === Qt.Key_Delete || event.key === Qt.Key_Backspace) {
                amount.reset()
            } else if ((forward || back) && event.modifiers & Qt.ShiftModifier) {
                amount.set(amount.value + (forward ? 10 : -10) * root.step)
                root.editor.settle()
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
            field.value = Qt.binding(() => Math.round(amount.value * field.parts))
        }

        Layout.preferredWidth: 54
        leftPadding: 6
        rightPadding: 8
        parts: root.step < 1 ? 100 : 1
        from: amount.least * field.parts
        to: amount.greatest * field.parts
        stepSize: root.step * field.parts
        value: Math.round(amount.value * field.parts)
        textFromValue: (value, locale) => {
            const digits = field.parts > 1 && value % field.parts !== 0 ? 2 : 0
            const text = Number(value / field.parts).toLocaleString(locale, "f", digits)
            return amount.least < 0 && value > 0 ? "+" + text : text
        }
        // An emptied field sets it back.
        valueFromText: (text, locale) => text.trim() === "" ? Math.round(amount.neutral * field.parts)
                                                            : field.read(text, locale, amount.value)
        validator: RegularExpressionValidator { regularExpression: /[-+−]?\d{0,3}([.,]\d{0,2})?/ }
        up.indicator: null
        down.indicator: null
        Accessible.name: root.label
        onValueModified: {
            amount.set(field.value / field.parts)
            root.editor.settle()
            // Changing it replaced the binding.
            field.follow()
        }
    }
}
