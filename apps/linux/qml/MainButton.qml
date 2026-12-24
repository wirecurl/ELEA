import QtQuick
import Elea

// The one button of a page or a panel that does what it is there for.
IconButton {
    fill: enabled ? Theme.accent : Theme.control
    hoverFill: Qt.lighter(Theme.accent, 1.15)
}
