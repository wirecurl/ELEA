import QtQuick
import QtQuick.Layouts
import Elea

// Asks for a name.
AppDialog {
    id: root

    // The name to start from.
    property string name
    // As long as the server takes.
    property int longest: 100
    readonly property string entered: field.text.trim()
    // Why it can't be that one; empty if it can.
    property string problem
    // What comes of it.
    property string outcome

    signal chosen(string name)

    acceptable: root.entered !== "" && root.problem === ""
    onAboutToShow: field.text = name
    onOpened: {
        field.forceActiveFocus()
        field.selectAll()
    }
    onAccepted: chosen(root.entered)

    contentItem: ColumnLayout {
        spacing: 8

        AppTextField {
            id: field
            objectName: "name"
            Layout.preferredWidth: 380
            maximumLength: root.longest
            invalid: root.problem !== ""
            placeholderText: qsTr("Name")
            Accessible.name: qsTr("Name")
            Accessible.description: about.text
            onAccepted: if (root.acceptable) root.accept()
        }
        AppLabel {
            id: about
            objectName: "aboutName"
            Layout.preferredWidth: 380
            visible: text !== ""
            text: root.problem !== "" ? root.problem : root.outcome
            wrapMode: Text.Wrap
            color: root.problem !== "" ? Theme.danger : Theme.secondaryText
            font.pixelSize: 13
        }
    }
}
