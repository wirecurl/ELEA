pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// Asks whether somebody is one of the people with their name, so nobody becomes one with another by accident.
AppDialog {
    id: root

    property var people: []
    // Whether it may be somebody else with this name.
    property bool orElse: false
    property var picked: null

    signal same(var person)
    signal somebodyElse()

    title: qsTr("Is it the same %1?").arg(root.picked?.name ?? "")
    acceptText: qsTr("Same person")
    onAboutToShow: root.picked = root.people[0]
    onAccepted: root.same(root.picked)

    contentItem: Column {
        spacing: 14

        Label {
            width: 440
            text: qsTr("If it is, their photos are shown together from now on. You can undo this.")
            wrapMode: Text.Wrap
            color: Theme.secondaryText
            font.pixelSize: 14
        }

        Repeater {
            model: root.people

            PersonDelegate {
                required property var modelData
                width: 440
                person: modelData
                checked: root.picked?.id === modelData.id
                // One alone is no choice.
                choice: root.people.length > 1
                onClicked: root.picked = modelData
            }
        }

        IconButton {
            visible: root.orElse
            text: qsTr("Somebody else with this name")
            fill: Theme.control
            onClicked: {
                root.close()
                root.somebodyElse()
            }
        }
    }
}
