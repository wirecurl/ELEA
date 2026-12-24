import QtQuick
import QtQuick.Controls.Basic
import Elea

// The field of a number in the editor.
SpinBox {
    id: root

    // How often the number shown goes into the whole one the field holds.
    property int parts: 1

    // What was typed with either decimal sign and either minus, `other` when it is no number.
    function read(text: string, locale: var, other: real): int {
        const plain = text.replace(/[°\s+]/g, "").replace("−", "-").replace(/[.,]/, locale.decimalPoint)
        try {
            return Math.round(Number.fromLocaleString(locale, plain) * root.parts)
        } catch (error) {
            return Math.round(other * root.parts)
        }
    }

    component Sign: Rectangle {
        required property bool pressed
        required property bool hovered
        required property string iconName

        implicitWidth: 28
        implicitHeight: 28
        radius: 7
        color: pressed ? Qt.lighter(Theme.controlHover, 1.4) : hovered && enabled ? Theme.controlHover : "transparent"
        Behavior on color { ColorAnimation { duration: 120 } }

        Image {
            anchors.centerIn: parent
            sourceSize: Qt.size(15, 15)
            source: Theme.icon(parent.iconName)
            opacity: parent.enabled ? 1 : 0.35
        }
    }

    implicitHeight: 32
    editable: true
    font.pixelSize: 13

    up.indicator: Sign {
        x: root.width - width - 2
        y: 2
        pressed: root.up.pressed
        hovered: root.up.hovered
        iconName: "plus"
    }
    down.indicator: Sign {
        x: 2
        y: 2
        pressed: root.down.pressed
        hovered: root.down.hovered
        iconName: "minus"
    }
    contentItem: TextInput {
        text: root.displayText
        font: root.font
        color: root.enabled ? Theme.text : Theme.tertiaryText
        selectionColor: Theme.accent
        selectedTextColor: Theme.text
        horizontalAlignment: root.up.indicator ? Text.AlignHCenter : Text.AlignRight
        verticalAlignment: Text.AlignVCenter
        validator: root.validator
        inputMethodHints: Qt.ImhFormattedNumbersOnly
        // The keys belong to the editor again.
        onAccepted: root.focus = false
    }
    background: Rectangle {
        radius: 8
        color: Theme.control
        border.width: root.activeFocus ? 2 : 0
        border.color: Theme.accent
    }
}
