import QtQuick
import QtQuick.Templates as T
import Elea

// The mark of `button`, which is one of a few of which one is chosen.
Rectangle {
    id: root

    required property T.AbstractButton button

    implicitWidth: 20
    implicitHeight: 20
    radius: height / 2
    color: button.checked ? (button.hovered || button.down ? Qt.lighter(Theme.accent, 1.15) : Theme.accent)
                          : button.down ? Theme.controlPressed : button.hovered ? Theme.controlHover : Theme.control
    border.width: button.checked ? 0 : 1.5
    border.color: Theme.trackHover
    opacity: button.enabled ? 1 : 0.4
    Behavior on color { ColorAnimation { duration: 120 } }

    Rectangle {
        anchors.centerIn: parent
        width: 8
        height: 8
        radius: 4
        color: Theme.text
        scale: root.button.checked ? 1 : 0
        Behavior on scale { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
    }
    Rectangle {
        anchors.fill: parent
        anchors.margins: -4
        radius: height / 2
        visible: root.button.visualFocus
        color: "transparent"
        border.width: 2
        border.color: Theme.accent
    }
}
