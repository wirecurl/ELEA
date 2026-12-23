import QtQuick
import QtQuick.Controls.Basic
import Elea

// A slider in the look of the app.
Slider {
    id: root

    // Lit up to the handle; off where the start of the track means nothing, as with an angle around zero.
    property bool filled: true

    background: Rectangle {
        x: root.leftPadding
        y: root.topPadding + (root.availableHeight - height) / 2
        width: root.availableWidth
        height: 4
        radius: 2
        color: Qt.rgba(1, 1, 1, 0.22)

        Rectangle {
            visible: root.filled
            width: root.visualPosition * parent.width
            height: parent.height
            radius: 2
            color: Theme.text
        }
        Rectangle {
            visible: !root.filled
            x: (parent.width - width) / 2
            y: (parent.height - height) / 2
            width: 2
            height: 12
            radius: 1
            color: Qt.rgba(1, 1, 1, 0.4)
        }
    }

    handle: Rectangle {
        x: root.leftPadding + root.visualPosition * (root.availableWidth - width)
        y: root.topPadding + (root.availableHeight - height) / 2
        width: 14
        height: 14
        radius: 7
        color: Theme.text
        border.width: root.visualFocus ? 2 : 0
        border.color: Theme.accent
        scale: root.pressed || root.hovered || root.visualFocus ? 1 : 0.7
        Behavior on scale { NumberAnimation { duration: 120 } }
    }
}
