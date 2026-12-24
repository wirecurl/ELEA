import QtQuick
import QtQuick.Effects
import Elea

// The panel of a menu, raised above the page.
Item {
    RectangularShadow {
        anchors.fill: panel
        radius: panel.radius
        blur: 36
        offset.y: 12
        color: Qt.rgba(0, 0, 0, 0.5)
    }
    Rectangle {
        id: panel
        anchors.fill: parent
        radius: 14
        color: Theme.surface
        border.width: 1
        border.color: Theme.surfaceBorder
    }
}
