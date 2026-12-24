import QtQuick
import QtQuick.Controls.Basic
import Elea

// A field for text in the look of the app.
TextField {
    id: root

    // Whether what it holds cannot be taken.
    property bool invalid: false

    font.pixelSize: 14
    color: enabled ? Theme.text : Theme.tertiaryText
    placeholderTextColor: Theme.tertiaryText
    selectionColor: Theme.accent
    selectedTextColor: Theme.text
    ContextMenu.menu: TextMenu { editor: root }

    background: FieldGround {
        implicitWidth: 200
        hovered: root.hovered && !root.activeFocus
        focused: root.activeFocus
        invalid: root.invalid
    }
}
