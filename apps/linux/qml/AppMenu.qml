import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Effects
import Elea

// A menu in the look of the app: a raised, rounded panel with rounded rows.
Menu {
    id: root

    // As a submenu: whether the menu above shows a row for it.
    property bool offered: true

    padding: 6
    margins: 8
    // Rows of submenus.
    delegate: AppMenuItem {
        visible: (subMenu as AppMenu)?.offered ?? true
    }
    transformOrigin: Item.TopRight

    enter: Transition {
        NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Theme.fast }
        NumberAnimation { property: "scale"; from: 0.96; to: 1; duration: Theme.fast; easing.type: Easing.OutCubic }
    }
    exit: Transition {
        NumberAnimation { property: "opacity"; from: 1; to: 0; duration: 120 }
    }

    background: Item {
        implicitWidth: 260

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
}
