import QtQuick
import QtQuick.Controls.Basic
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

    // Why the photos cannot come back; not a choice.
    Label {
        visible: root.where.others
        height: visible ? implicitHeight : 0
        width: root.availableWidth
        leftPadding: 12
        rightPadding: 12
        topPadding: 4
        bottomPadding: 8
        text: qsTr("Only the person who added a photo to the shared library can move it back.")
        wrapMode: Text.Wrap
        color: Theme.secondaryText
        font.pixelSize: 12
    }
}
