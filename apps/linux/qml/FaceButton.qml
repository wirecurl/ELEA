import QtQuick
import QtQuick.Controls.Basic
import Elea

// One face among others, to choose it.
AbstractButton {
    id: root

    required property string face
    // Its place among the others, from 1, which is all there is to call it.
    required property int number

    implicitHeight: width
    hoverEnabled: true
    padding: 4
    Accessible.name: qsTr("Face %L1").arg(root.number)

    contentItem: Face {
        face: root.face
    }

    background: Rectangle {
        radius: width / 2
        color: root.hovered ? Theme.controlHover : "transparent"
        border.width: root.checked || root.visualFocus ? 3 : 0
        border.color: Theme.accent
    }

    Rectangle {
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        width: 24
        height: 24
        radius: 12
        visible: root.checked
        color: Theme.accent

        Image {
            anchors.centerIn: parent
            width: 16
            height: 16
            source: Theme.icon("check")
            sourceSize: Qt.size(32, 32)
        }
    }
}
