pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// Chooses the order an album shows its photos in, on this computer alone.
IconButton {
    id: root

    required property int order

    signal chosen(int order)

    readonly property list<var> options: [
        { value: Library.AlbumOrder.Oldest, label: qsTr("Oldest first") },
        { value: Library.AlbumOrder.Newest, label: qsTr("Newest first") },
        { value: Library.AlbumOrder.Added, label: qsTr("Date added") }
    ]

    height: 36
    fill: Theme.control
    text: options.find(option => option.value === order).label
    tip: qsTr("Sort by")
    Accessible.description: text
    ToolTip.visible: hovered && !menu.visible
    onClicked: menu.open()

    AppMenu {
        id: menu
        y: root.height + 10
        x: root.width - width

        Repeater {
            model: root.options

            AppMenuItem {
                required property var modelData
                text: modelData.label
                checkable: true
                checked: root.order === modelData.value
                onTriggered: root.chosen(modelData.value)
            }
        }
    }
}
