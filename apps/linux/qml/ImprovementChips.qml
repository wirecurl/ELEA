pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Elea

// Chooses between the looks of the whole photo and what can be made of its sky and of its persons or its subject.
RowLayout {
    id: root

    required property Improvements improvements

    spacing: 6
    uniformCellSizes: true
    Accessible.role: Accessible.Grouping
    Accessible.name: qsTr("What should look better?")

    component Part: Choice {
        id: part

        required property int value
        // Whether it is being looked for.
        property bool sought: false

        Layout.fillWidth: true
        leftPadding: 4
        rightPadding: 4
        chosen: root.improvements.part === part.value
        Accessible.name: part.sought ? qsTr("%1, is being looked for").arg(part.text) : part.text
        // Also the chosen one, which tries once more.
        onClicked: root.improvements.choosePart(part.value)

        AppBusyIndicator {
            anchors.right: parent.right
            anchors.rightMargin: 5
            anchors.verticalCenter: parent.verticalCenter
            width: 12
            height: 12
            running: part.sought && !part.chosen
        }
    }

    Part {
        objectName: "improvePhoto"
        value: Improvements.Part.Photo
        text: qsTr("Whole photo")
    }
    Part {
        objectName: "improveSky"
        visible: root.improvements.offersSky
        value: Improvements.Part.Sky
        sought: root.improvements.skyState === Improvements.State.Searching
        text: qsTr("Sky")
    }
    Part {
        objectName: "improveSubject"
        visible: root.improvements.offersSubject
        value: Improvements.Part.Subject
        sought: root.improvements.subjectState === Improvements.State.Searching
        text: root.improvements.nobody ? qsTr("Subject") : qsTr("People")
    }
}
