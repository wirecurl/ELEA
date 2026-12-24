import QtQuick
import QtQuick.Controls.Basic
import Elea

// A menu in the look of the app: a raised, rounded panel with rounded rows.
Menu {
    id: root

    // As a submenu: whether the menu above shows a row for it.
    property bool offered: true
    // The key that opens it at once and the icon, both shown in that row.
    property string key
    property string iconName

    padding: 6
    margins: 8
    // Rows of submenus.
    delegate: AppMenuItem {
        visible: (subMenu as AppMenu)?.offered ?? true
        hint: (subMenu as AppMenu)?.key ?? ""
        iconName: (subMenu as AppMenu)?.iconName ?? ""
    }
    transformOrigin: Item.TopRight

    enter: Transition {
        NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Theme.fast }
        NumberAnimation { property: "scale"; from: 0.96; to: 1; duration: Theme.fast; easing.type: Easing.OutCubic }
    }
    exit: Transition {
        NumberAnimation { property: "opacity"; from: 1; to: 0; duration: 120 }
    }

    background: RaisedPanel {
        implicitWidth: 260
    }
}
