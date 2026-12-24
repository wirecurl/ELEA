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

    spacing: 10

    EditAmount {
        id: amount
        editor: root.editor
        setting: root.setting
        index: root.index
    }

    Label {
        Layout.preferredWidth: root.labelWidth
        text: root.label
        elide: Text.ElideRight
        color: Theme.text
        font.pixelSize: 14
        // The controls beside it have the name.
        Accessible.ignored: true

        TapHandler { onDoubleTapped: amount.reset() }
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
    SpinBox {
        id: field
        objectName: "field"

        // It takes whole numbers only.
        readonly property int parts: root.step < 1 ? 100 : 1

        function follow() {
            field.value = Qt.binding(() => Math.round(amount.value * field.parts))
        }

        Layout.preferredWidth: 54
        implicitHeight: 32
        leftPadding: 6
        rightPadding: 8
        from: amount.least * field.parts
        to: amount.greatest * field.parts
        stepSize: root.step * field.parts
        editable: true
        value: Math.round(amount.value * field.parts)
        textFromValue: (value, locale) => {
            const digits = field.parts > 1 && value % field.parts !== 0 ? 2 : 0
            const text = Number(value / field.parts).toLocaleString(locale, "f", digits)
            return amount.least < 0 && value > 0 ? "+" + text : text
        }
        valueFromText: (text, locale) => {
            // An emptied field sets it back.
            if (text.trim() === "")
                return Math.round(amount.neutral * field.parts)
            try {
                const plain = text.replace(/[\s+]/g, "").replace("−", "-").replace(/[.,]/, locale.decimalPoint)
                return Math.round(Number.fromLocaleString(locale, plain) * field.parts)
            } catch (error) {
                return Math.round(amount.value * field.parts)
            }
        }
        validator: RegularExpressionValidator { regularExpression: /[-+−]?\d{0,3}([.,]\d{0,2})?/ }
        font.pixelSize: 13
        up.indicator: null
        down.indicator: null
        Accessible.name: root.label
        onValueModified: {
            amount.set(field.value / field.parts)
            root.editor.settle()
            // Changing it replaced the binding.
            field.follow()
        }

        contentItem: TextInput {
            text: field.displayText
            font: field.font
            color: field.enabled ? Theme.text : Theme.tertiaryText
            selectionColor: Theme.accent
            selectedTextColor: Theme.text
            horizontalAlignment: Text.AlignRight
            verticalAlignment: Text.AlignVCenter
            validator: field.validator
            inputMethodHints: Qt.ImhFormattedNumbersOnly
            // The keys belong to the editor again.
            onAccepted: field.focus = false
        }
        background: Rectangle {
            radius: 8
            color: Theme.control
            border.width: field.activeFocus ? 2 : 0
            border.color: Theme.accent
        }
    }
}
