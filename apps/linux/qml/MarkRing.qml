import QtQuick
import Elea

// A circle over a photo, white on dark, whose middle is where this is.
Item {
    id: root

    // How far it is from the middle.
    required property real reach
    property color color: Theme.text

    component Ring: Rectangle {
        required property real reach

        x: -reach
        y: -reach
        width: 2 * reach
        height: 2 * reach
        radius: reach
        color: "transparent"
    }

    Ring {
        reach: root.reach + 0.75
        border.width: 3
        border.color: Theme.lineEdge
    }
    Ring {
        reach: root.reach
        border.width: 1.5
        border.color: root.color
    }
}
