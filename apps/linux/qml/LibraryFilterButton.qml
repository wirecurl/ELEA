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

    readonly property string choice: options.find(option => option.value === Library.libraryFilter).label
    readonly property bool leavesOut: Library.libraryFilter !== Library.LibraryFilter.All
    property bool hasChoice: Library.hasSharedLibrary
    // On a page that only follows the choice made for the photos, which has the button just while a library is left out.
    property bool following: false
    readonly property bool offered: hasChoice && (!following || leavesOut)
    // Only an icon, lit while it hides a library.
    property bool compact: following
    // The width it takes with its text, and the paddings an IconButton has around that.
    readonly property real unfolded: metrics.advanceWidth + 30

    objectName: "libraryFilterButton"
    visible: offered
    height: 36
    width: compact ? height : implicitWidth
    outlined: !compact
    fill: compact && leavesOut ? Theme.accent : "transparent"
    iconName: !compact ? "" : Library.libraryFilter === Library.LibraryFilter.Personal ? "person" : "people"
    text: compact ? "" : choice
    tip: compact ? choice : qsTr("Show Library")
    onClicked: menu.open()

    TextMetrics {
        id: metrics
        font: root.font
        text: root.choice
    }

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
