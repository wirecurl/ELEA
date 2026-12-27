pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// Chooses somebody with an account on the server.
ListView {
    id: root

    // [{value, label}]: ids and names.
    property var people: []
    // The id of who is chosen.
    property string chosen

    width: 380
    height: Math.min(contentHeight, 264)
    visible: count > 0
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    model: root.people
    ScrollBar.vertical: ScrollBar {}

    delegate: RadioDelegate {
        id: person
        required property var modelData
        width: root.width
        text: person.modelData.label
        Accessible.name: text
        checked: person.modelData.value === root.chosen
        onClicked: root.chosen = person.modelData.value

        indicator: RadioMark {
            x: person.width - width - person.rightPadding
            y: (person.height - height) / 2
            button: person
        }
        contentItem: Row {
            spacing: 12

            Initials {
                width: 32
                height: 32
                name: person.text
                color: Theme.accent
            }
            AppLabel {
                anchors.verticalCenter: parent.verticalCenter
                width: person.availableWidth - person.indicator.width - 32 - 2 * parent.spacing
                text: person.text
                elide: Text.ElideRight
                color: Theme.text
                font.pixelSize: 14
                font.weight: Font.Medium
            }
        }
        background: Rectangle {
            radius: 10
            color: person.hovered || person.visualFocus ? Theme.controlHover : "transparent"
        }
    }
}
