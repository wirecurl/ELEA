pragma ComponentBehavior: Bound
import QtQuick
import Elea

// Asks what a photo shows.
AppDialog {
    id: root

    property real key: -1
    // As Library.contents has them.
    property list<int> before
    property list<int> shown

    function ask(key: real, contents: var) {
        root.key = key
        root.before = contents
        root.shown = contents
        root.open()
    }

    title: qsTr("What this photo is recognised as")
    acceptText: qsTr("Save")
    acceptable: root.shown.length !== root.before.length || root.shown.some(content => !root.before.includes(content))

    contentItem: Column {
        spacing: 16

        Paragraph {
            width: 380
            text: qsTr("What you choose counts for everyone who sees this library, and the server leaves it as it is.")
        }
        Column {
            spacing: 14

            Repeater {
                model: [Library.Content.Document, Library.Content.Receipt, Library.Content.Handwriting,
                        Library.Content.Illustration]

                AppSwitch {
                    required property int modelData
                    text: Library.contentName(modelData)
                    checked: root.shown.includes(modelData)
                    onToggled: root.shown = checked ? [...root.shown, modelData]
                                                    : root.shown.filter(content => content !== modelData)
                }
            }
        }
    }
}
