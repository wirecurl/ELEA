import QtQuick
import Elea

// The ground of a control that holds a value.
Rectangle {
    property bool hovered: false
    property bool pressed: false
    property bool focused: false
    property bool invalid: false

    implicitWidth: 140
    implicitHeight: 40
    radius: 8
    color: !enabled ? Theme.control : pressed ? Theme.controlPressed : hovered ? Theme.controlHover : Theme.control
    border.width: focused ? 2 : invalid ? 1 : 0
    border.color: invalid ? Theme.danger : Theme.accent
    Behavior on color { ColorAnimation { duration: 120 } }
}
