import QtQuick
import Elea

// Switches a Peek, or shows it for as long as it is held.
IconButton {
    id: root

    required property Peek peek
    // The key that does the same.
    property string key
    property string label
    property bool pressedBefore: false

    fill: root.peek.on ? Theme.accent : Theme.control
    hoverFill: root.peek.on ? Qt.lighter(Theme.accent, 1.15) : Theme.controlHover
    tip: qsTr("%1 (%2, hold for a glance)").arg(root.label).arg(root.key)
    Accessible.name: root.label
    Accessible.checkable: true
    Accessible.checked: root.peek.on

    onPressed: {
        root.pressedBefore = true
        root.peek.press()
    }
    onReleased: root.peek.release()
    onCanceled: {
        root.pressedBefore = false
        root.peek.release()
    }
    // A screen reader clicks without pressing first.
    onClicked: {
        if (!root.pressedBefore) {
            root.peek.press()
            root.peek.since = 0
        }
        root.pressedBefore = false
    }
}
