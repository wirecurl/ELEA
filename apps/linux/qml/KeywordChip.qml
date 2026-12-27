import QtQuick
import Elea

// A keyword to add, or one that goes when it is pressed.
IconButton {
    id: root

    property bool removable: false

    implicitHeight: 32
    width: Math.min(implicitWidth, 400)
    outlined: !root.removable
    fill: root.removable ? Theme.control : "transparent"
    iconName: root.removable ? "close" : ""
    // With the cross behind the word.
    LayoutMirroring.enabled: root.removable
    leftPadding: 14
    rightPadding: root.removable ? 10 : 14
    tip: root.removable ? qsTr("Remove “%1”").arg(root.text) : ""
    font.pixelSize: 13
    icon.width: 14
    icon.height: 14
}
