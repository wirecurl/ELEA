import QtQuick
import Elea

// What a person is called while one of them is chosen, on the photo and on their small picture. A screen reader has it
// from the name of that.
Rectangle {
    id: root

    property alias letter: label.text
    property bool pointed: false
    property real size: 22

    width: root.size
    height: root.size
    radius: root.size / 2
    color: root.pointed ? Theme.accent : Qt.rgba(0, 0, 0, 0.6)

    AppLabel {
        id: label
        anchors.centerIn: parent
        color: Theme.text
        font.pixelSize: root.size < 20 ? 10 : 12
        font.weight: Font.Medium
        Accessible.ignored: true
    }
}
