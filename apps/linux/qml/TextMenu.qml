import QtQuick
import Elea

// The menu of a field for text.
AppMenu {
    id: root

    // A TextInput or a TextEdit, which have no type in common.
    required property var editor
    readonly property bool writable: !root.editor.readOnly
    readonly property bool selected: root.editor.selectedText !== ""
    // Only a TextInput can hide what it holds.
    readonly property bool readable: (root.editor.echoMode ?? TextInput.Normal) === TextInput.Normal

    transformOrigin: Item.TopLeft

    AppMenuItem {
        text: qsTr("Undo")
        visible: root.writable
        enabled: root.editor.canUndo
        onTriggered: root.editor.undo()
    }
    AppMenuItem {
        text: qsTr("Redo")
        visible: root.writable
        enabled: root.editor.canRedo
        onTriggered: root.editor.redo()
    }
    AppMenuSeparator { visible: root.writable }
    AppMenuItem {
        text: qsTr("Cut")
        visible: root.writable
        enabled: root.selected && root.readable
        onTriggered: root.editor.cut()
    }
    AppMenuItem {
        text: qsTr("Copy")
        enabled: root.selected && root.readable
        onTriggered: root.editor.copy()
    }
    AppMenuItem {
        text: qsTr("Paste")
        visible: root.writable
        enabled: root.editor.canPaste
        onTriggered: root.editor.paste()
    }
    AppMenuItem {
        text: qsTr("Delete")
        visible: root.writable
        enabled: root.selected
        onTriggered: root.editor.remove(root.editor.selectionStart, root.editor.selectionEnd)
    }
    AppMenuSeparator {}
    AppMenuItem {
        text: qsTr("Select all")
        enabled: root.editor.length > 0
        onTriggered: root.editor.selectAll()
    }
}
