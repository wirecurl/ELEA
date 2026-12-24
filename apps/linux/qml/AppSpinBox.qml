import QtQuick
import QtQuick.Controls.Basic
import Elea

// A whole number in the look of the app.
SpinBox {
    id: root

    component Sign: Rectangle {
        required property bool pressed
        required property bool hovered
        required property string iconName

        y: 2
        implicitWidth: 28
        radius: 7
        color: pressed ? Theme.controlPressed : hovered && enabled ? Theme.controlHover : "transparent"
        Behavior on color { ColorAnimation { duration: 120 } }

        Image {
            anchors.centerIn: parent
            sourceSize: Qt.size(15, 15)
            source: Theme.icon(parent.iconName)
            opacity: parent.enabled ? 1 : 0.35
        }
    }

    // Tells of each number while it is typed, which the box takes over only at the end. With `live` it would, but then
    // it ignores textFromValue.
    signal typed(int value)

    editable: true
    font.pixelSize: 14

    up.indicator: Sign {
        x: root.width - width - 2
        height: root.height - 4
        pressed: root.up.pressed
        hovered: root.up.hovered
        iconName: "plus"
    }
    down.indicator: Sign {
        x: 2
        height: root.height - 4
        pressed: root.down.pressed
        hovered: root.down.hovered
        iconName: "minus"
    }
    contentItem: TextInput {
        id: input
        text: root.displayText
        font: root.font
        color: root.enabled ? Theme.text : Theme.tertiaryText
        selectionColor: Theme.accent
        selectedTextColor: Theme.text
        horizontalAlignment: root.up.indicator ? Text.AlignHCenter : Text.AlignRight
        verticalAlignment: Text.AlignVCenter
        clip: width < implicitWidth
        readOnly: !root.editable
        validator: root.validator
        inputMethodHints: root.inputMethodHints
        ContextMenu.menu: TextMenu { editor: input }
        onTextEdited: if (acceptableInput) root.typed(root.valueFromText(text, root.locale))
    }
    background: FieldGround {
        focused: root.activeFocus
    }
}
