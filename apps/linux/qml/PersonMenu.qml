import QtQuick
import Elea

// What can be done with a person.
AppMenu {
    id: root

    required property PersonActions actions
    // As in Library.people.
    property var person: null

    AppMenuItem {
        text: (root.person?.name ?? "") === "" ? qsTr("Add name…") : qsTr("Rename…")
        onTriggered: root.actions.askName(root.person)
    }
    AppMenuItem {
        text: qsTr("Merge with…")
        onTriggered: root.actions.askMerge(root.person)
    }
    AppMenuItem {
        text: qsTr("Choose cover photo…")
        onTriggered: root.actions.askCover(root.person)
    }
    AppMenuSeparator {}
    AppMenuItem {
        visible: (root.person?.name ?? "") !== ""
        text: qsTr("Remove name")
        onTriggered: root.actions.rename(root.person, "")
    }
    AppMenuItem {
        text: root.person?.hidden ? qsTr("Show") : qsTr("Hide")
        onTriggered: root.actions.toggleHidden(root.person)
    }
}
