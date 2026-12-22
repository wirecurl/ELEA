import QtQuick
import Elea

// Chooses which of the user's libraries timelines show: both, or the personal or the shared one alone.
IconButton {
    id: root

    readonly property list<var> options: [
        { value: Library.LibraryFilter.All, label: qsTr("Both Libraries") },
        { value: Library.LibraryFilter.Personal, label: qsTr("Personal Library") },
        { value: Library.LibraryFilter.Shared, label: qsTr("Shared Library") }
    ]

    height: 36
    fill: Theme.control
    text: options.find(option => option.value === Library.libraryFilter).label
    tip: qsTr("Show Library")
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
                checked: Library.libraryFilter === modelData.value
                onTriggered: Library.libraryFilter = modelData.value
            }
        }
    }
}
