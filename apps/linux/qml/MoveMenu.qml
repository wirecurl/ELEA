import QtQuick
import Elea

// Moves photos into the shared library or back into the user's own. Read only when it opens, as asking where a large
// selection is takes a moment.
AppMenu {
    id: root

    // Gives the keys to move.
    required property var keys
    property var where: ({ personal: false, shared: false, others: false })

    signal chosen(bool shared)

    title: qsTr("Move to Library")
    iconName: "people"
    onAboutToShow: where = Library.whereabouts(keys())

    AppMenuItem {
        iconName: "people"
        text: qsTr("Shared Library")
        enabled: root.where.personal
        onTriggered: root.chosen(true)
    }
    AppMenuItem {
        iconName: "person"
        text: qsTr("Personal Library")
        enabled: root.where.shared && !root.where.others
        onTriggered: root.chosen(false)
    }

    MenuNote {
        visible: root.where.others
        width: root.availableWidth
        topPadding: 4
        text: qsTr("Only the person who added a photo to the shared library can move it back.")
    }
}
