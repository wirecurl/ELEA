import QtQuick
import Elea

// One of a few options that stand side by side.
IconButton {
    id: root

    property bool chosen: false

    implicitHeight: 36
    fill: root.chosen ? Theme.accent : Theme.control
    hoverFill: root.chosen ? Qt.lighter(Theme.accent, 1.15) : Theme.controlHover
    Accessible.role: Accessible.RadioButton
    Accessible.checkable: true
    Accessible.checked: root.chosen
}
