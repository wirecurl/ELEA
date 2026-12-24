import QtQuick
import QtQuick.Controls.Basic
import Elea

// How far something is, in the look of the app.
ProgressBar {
    id: root

    background: Rectangle {
        implicitWidth: 200
        implicitHeight: 4
        radius: height / 2
        color: Theme.track
    }
    contentItem: Item {
        implicitHeight: 4

        Rectangle {
            width: root.visualPosition * parent.width
            height: parent.height
            radius: height / 2
            color: Theme.accent
        }
    }
}
