import QtQuick
import QtQuick.Controls.Basic
import Elea

// A row of an AppMenu, with the keys that do the same at its right end, or a check mark when it is checkable. A
// hidden row takes no room.
MenuItem {
    id: root

    property string hint
    readonly property string trailing: subMenu !== null ? "›" : checkable ? (checked ? "✓" : "") : hint

    implicitHeight: 38
    height: visible ? implicitHeight : 0
    // The arrow keys of a menu go to whatever takes the focus, seen or not.
    activeFocusOnTab: visible
    leftPadding: 12
    rightPadding: 12
    font.pixelSize: 14
    font.weight: Font.Medium

    contentItem: Item {
        implicitWidth: label.implicitWidth + (root.trailing !== "" ? hintLabel.implicitWidth + 24 : 0) + (root.subMenu !== null ? 24 : 0)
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
            text: root.trailing
            font.pixelSize: root.subMenu !== null ? 18 : 13
            color: root.checkable ? Theme.accent : Theme.tertiaryText
        }
    }

    // The check mark shows at the end instead.
    indicator: null

    background: Rectangle {
        radius: 8
        color: root.down ? Qt.lighter(Theme.controlHover, 1.4) : root.highlighted ? Theme.controlHover : "transparent"
    }
}
