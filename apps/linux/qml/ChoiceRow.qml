import QtQuick
import QtQuick.Controls.Basic
import Elea

// A row of a list to choose from that drops down, as the rows of an AppMenu look.
ItemDelegate {
    id: root

    // Marked as what holds now.
    property bool chosen: false

    implicitHeight: 38
    leftPadding: 12
    rightPadding: 12
    font.pixelSize: 14
    font.weight: Font.Medium
    Accessible.name: text

    contentItem: Item {
        AppLabel {
            anchors.left: parent.left
            anchors.right: root.chosen ? mark.left : parent.right
            anchors.rightMargin: root.chosen ? 12 : 0
            anchors.verticalCenter: parent.verticalCenter
            text: root.text
            font: root.font
            color: root.enabled ? Theme.text : Theme.tertiaryText
            elide: Text.ElideRight
        }
        AppLabel {
            id: mark
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            visible: root.chosen
            text: "✓"
            font.pixelSize: 13
            color: Theme.accent
        }
    }
    background: Rectangle {
        radius: 8
        color: root.down ? Theme.controlPressed : root.highlighted || root.hovered ? Theme.controlHover : "transparent"
    }
}
