import QtQuick
import QtQuick.Controls.Basic
import Elea

// A row of an AppMenu, with an icon before its words where the others have one too, and the keys that do the same at its
// right end, or a tick when it is on. A hidden row takes no room.
MenuItem {
    id: root

    property string iconName
    property string hint
    // A row that is on or off. Not `checkable`, which has a click tick it, whatever comes of that.
    property bool tickable: false
    property bool ticked: false
    readonly property string trailing: tickable ? (ticked ? "✓" : "") : hint

    Accessible.name: text
    Accessible.checkable: tickable
    Accessible.checked: ticked

    implicitHeight: 38
    height: visible ? implicitHeight : 0
    // The arrow keys of a menu go to whatever takes the focus, seen or not.
    activeFocusOnTab: visible
    leftPadding: 12
    rightPadding: 12
    font.pixelSize: 14
    font.weight: Font.Medium

    contentItem: Item {
        implicitWidth: label.anchors.leftMargin + label.implicitWidth + (root.trailing !== "" ? hintLabel.implicitWidth + 24 : 0) + (root.subMenu !== null ? pointer.implicitWidth + 24 : 0)
        implicitHeight: label.implicitHeight

        Image {
            id: picture
            anchors.verticalCenter: parent.verticalCenter
            visible: root.iconName !== ""
            source: visible ? Theme.icon(root.iconName) : ""
            sourceSize: Qt.size(18, 18)
            opacity: root.enabled ? 1 : 0.35
        }
        AppLabel {
            id: label
            anchors.left: parent.left
            anchors.leftMargin: picture.visible ? 30 : 0
            anchors.right: hintLabel.left
            anchors.rightMargin: hintLabel.text !== "" ? 24 : 0
            anchors.verticalCenter: parent.verticalCenter
            text: root.text
            font: root.font
            color: root.enabled ? Theme.text : Theme.tertiaryText
            elide: Text.ElideRight
        }

        AppLabel {
            id: hintLabel
            anchors.right: root.subMenu !== null ? pointer.left : parent.right
            anchors.rightMargin: root.subMenu !== null ? 10 : 0
            anchors.verticalCenter: parent.verticalCenter
            text: root.trailing
            font.pixelSize: 13
            color: root.tickable ? Theme.accent : Theme.tertiaryText
        }

        AppLabel {
            id: pointer
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            visible: root.subMenu !== null
            text: "›"
            font.pixelSize: 18
            color: Theme.tertiaryText
        }
    }

    // The tick and the pointer show at the end instead.
    indicator: null
    arrow: null

    background: Rectangle {
        radius: 8
        color: root.down ? Theme.controlPressed : root.highlighted ? Theme.controlHover : "transparent"
    }
}
