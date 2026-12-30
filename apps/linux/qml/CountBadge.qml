import QtQuick
import Elea

// How many of something there are that somebody should look at, over the corner of what leads to them.
Rectangle {
    id: root

    required property int count

    visible: root.count > 0
    width: Math.max(height, number.implicitWidth + 10)
    height: 18
    radius: height / 2
    color: Theme.accent

    AppLabel {
        id: number
        anchors.centerIn: parent
        text: Qt.locale().toString(root.count)
        color: Theme.text
        font.pixelSize: 11
        font.weight: Font.Bold
    }
}
