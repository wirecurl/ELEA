import QtQuick
import QtQuick.Controls.Basic
import Elea

// Asks for the name of the shared library.
AppDialog {
    id: root

    // The name to start from.
    property string name

    signal chosen(string name)

    acceptable: field.text.trim() !== ""
    onAboutToShow: field.text = name
    onOpened: {
        field.forceActiveFocus()
        field.selectAll()
    }
    onAccepted: chosen(field.text.trim())

    TextField {
        id: field
        implicitWidth: 380
        font.pixelSize: 14
        // As long as the server takes.
        maximumLength: 100
        placeholderText: qsTr("Name")
        Accessible.name: qsTr("Name")
        onAccepted: if (root.acceptable) root.accept()
    }
}
