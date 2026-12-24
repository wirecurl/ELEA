import QtQuick
import Elea

// One of a few options that stand side by side: an outline with a word, filled once it is the one.
IconButton {
    id: root

    property bool chosen: false

    implicitHeight: 36
    outlined: !root.chosen
    fill: root.chosen ? Theme.accent : "transparent"
    hoverFill: root.chosen ? Qt.lighter(Theme.accent, 1.15) : Theme.controlHover
    Accessible.role: Accessible.RadioButton
    Accessible.checkable: true
    Accessible.checked: root.chosen
}
