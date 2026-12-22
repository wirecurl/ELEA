import QtQuick
import QtQuick.Controls.Basic
import Elea

// A row of an AppMenu, with the keys that do the same at its right end. A hidden row takes no room.
MenuItem {
    id: root

    property string hint

    implicitHeight: 38
    height: visible ? implicitHeight : 0
    leftPadding: 12
    rightPadding: 12
    font.pixelSize: 14
    font.weight: Font.Medium

    contentItem: Item {
        implicitWidth: label.implicitWidth + (hintLabel.text !== "" ? hintLabel.implicitWidth + 24 : 0) + (root.subMenu !== null ? 24 : 0)
        implicitHeight: label.implicitHeight

        Label {
            id: label
            anchors.left: parent.left
            anchors.right: hintLabel.left
            anchors.rightMargin: hintLabel.text !== "" ? 24 : 0
            anchors.verticalCenter: parent.verticalCenter
            text: root.text
            font: root.font
            color: root.enabled ? Theme.text : Theme.tertiaryText
            elide: Text.ElideRight
        }

        Label {
            id: hintLabel
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            text: root.subMenu !== null ? "›" : root.hint
            font.pixelSize: root.subMenu !== null ? 18 : 13
            color: Theme.tertiaryText
        }
    }

    background: Rectangle {
        radius: 8
        color: root.down ? Qt.lighter(Theme.controlHover, 1.4) : root.highlighted ? Theme.controlHover : "transparent"
    }
}
