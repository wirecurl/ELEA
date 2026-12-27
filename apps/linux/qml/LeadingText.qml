import QtQuick
import QtQuick.Controls.Basic
import Elea

// Information that leads on to where there is more of it.
AbstractButton {
    id: root

    property string iconName
    property color color: Theme.secondaryText
    // Where the arrow points: to another place, or in degrees down to what unfolds and up to what folds away.
    property real pointing: 0

    implicitHeight: 32
    leftPadding: 8
    rightPadding: 4
    spacing: 6
    hoverEnabled: true
    focusPolicy: Qt.TabFocus
    font.pixelSize: 13
    font.weight: Font.Medium
    Accessible.name: text

    contentItem: Row {
        spacing: root.spacing

        Image {
            anchors.verticalCenter: parent.verticalCenter
            visible: root.iconName !== ""
            source: root.iconName !== "" ? Theme.icon(root.iconName) : ""
            sourceSize: Qt.size(16, 16)
            opacity: root.color.a
        }
        AppLabel {
            anchors.verticalCenter: parent.verticalCenter
            text: root.text
            color: root.color
            font: root.font
        }
        Image {
            anchors.verticalCenter: parent.verticalCenter
            source: Theme.icon("next")
            sourceSize: Qt.size(14, 14)
            rotation: root.pointing
            opacity: Theme.secondaryText.a
        }
    }
    background: Rectangle {
        radius: height / 2
        color: root.down ? Theme.controlPressed : root.hovered ? Theme.controlHover : "transparent"
        border.width: root.visualFocus ? 2 : 0
        border.color: Theme.accent
    }
}
