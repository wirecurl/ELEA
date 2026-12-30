import QtQuick
import QtQuick.Controls.Basic
import Elea

// A version of a photo as a small picture over its name.
AbstractButton {
    id: tile

    property string name
    // Null until it is drawn.
    property var picture
    // Whether it has the frame, and whether the check.
    property bool chosen: false
    property bool marked: false

    implicitWidth: 88
    implicitHeight: 104
    padding: 4
    hoverEnabled: true
    opacity: tile.enabled ? 1 : 0.4
    Accessible.name: tile.name
    Accessible.checkable: true
    Accessible.checked: tile.chosen
    ToolTip.text: tile.name
    ToolTip.visible: tile.hovered && label.truncated
    ToolTip.delay: 700

    background: Rectangle {
        radius: 12
        color: tile.hovered ? Theme.controlHover : "transparent"
    }
    contentItem: Item {
        Rectangle {
            id: ground
            width: parent.width
            height: 56
            radius: 10
            color: Theme.control
            opacity: tile.chosen || tile.hovered ? 1 : 0.7
            Behavior on opacity { NumberAnimation { duration: Theme.fast } }

            StylePicture {
                anchors.fill: parent
                radius: parent.radius
                image: tile.picture
            }
        }
        Rectangle {
            anchors.fill: ground
            visible: tile.chosen
            radius: ground.radius
            color: "transparent"
            border.width: tile.visualFocus ? 3 : 2
            border.color: Theme.accent
        }
        Rectangle {
            objectName: "check"
            anchors.right: ground.right
            anchors.bottom: ground.bottom
            anchors.margins: 5
            visible: tile.marked
            width: 18
            height: 18
            radius: 9
            color: Theme.accent

            Image {
                anchors.centerIn: parent
                source: Theme.icon("check")
                sourceSize: Qt.size(12, 12)
            }
        }
        AppLabel {
            id: label
            anchors.top: ground.bottom
            anchors.topMargin: 5
            width: parent.width
            text: tile.name
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            maximumLineCount: 2
            elide: Text.ElideRight
            color: tile.chosen ? Theme.text : Theme.secondaryText
            font.pixelSize: 12
            font.weight: tile.chosen ? Font.Medium : Font.Normal
        }
    }
}
