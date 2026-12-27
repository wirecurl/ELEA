import QtQuick
import Elea

// The mark of something that is chosen or not, or in part.
Rectangle {
    id: root

    // Of Qt.CheckState.
    required property int checkState

    implicitWidth: 22
    implicitHeight: 22
    radius: 6
    color: root.checkState !== Qt.Unchecked ? Theme.accent : "transparent"
    border.width: root.checkState !== Qt.Unchecked ? 0 : 1.5
    border.color: Theme.trackHover

    Image {
        anchors.centerIn: parent
        visible: root.checkState !== Qt.Unchecked
        sourceSize: Qt.size(15, 15)
        source: Theme.icon(root.checkState === Qt.PartiallyChecked ? "minus" : "check")
    }
}
