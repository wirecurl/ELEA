import QtQuick
import QtQuick.Controls.Basic
import Elea

// A person in a list to choose from: the face, the name and how many photos there are.
RadioDelegate {
    id: root

    required property var person
    // Shows whether it is chosen.
    property bool choice: true

    text: root.person.name
    Accessible.name: text
    enabled: root.choice
    padding: 8

    indicator: RadioMark {
        x: root.width - width - root.rightPadding
        y: (root.height - height) / 2
        visible: root.choice
        button: root
    }
    contentItem: Row {
        spacing: 12

        Face {
            width: 36
            height: 36
            face: root.person.cover
        }
        Column {
            anchors.verticalCenter: parent.verticalCenter
            width: root.availableWidth - (root.choice ? root.indicator.width : 0) - 36 - 2 * parent.spacing

            AppLabel {
                width: parent.width
                text: root.text
                elide: Text.ElideRight
                color: Theme.text
                font.pixelSize: 14
                font.weight: Font.Medium
            }
            AppLabel {
                width: parent.width
                text: qsTr("%Ln photo(s)", "", root.person.count)
                elide: Text.ElideRight
                color: Theme.secondaryText
                font.pixelSize: 12
            }
        }
    }
    background: Rectangle {
        radius: 10
        color: root.hovered || root.visualFocus ? Theme.controlHover : "transparent"
    }
}
