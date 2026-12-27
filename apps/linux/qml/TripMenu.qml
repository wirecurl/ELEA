import QtQuick
import Elea

// What can be done with a trip.
AppMenu {
    id: root

    required property TripActions actions
    // As in Library.trips.
    property var trip: null

    AppMenuItem {
        iconName: "pencil"
        text: (root.trip?.ownName ?? "") === "" ? qsTr("Add name…") : qsTr("Rename…")
        onTriggered: root.actions.askName(root.trip)
    }
    PinMenuItem {
        visible: Library.offersPins && root.trip?.hidden === false
        pin: ({ kind: Library.PinKind.Trip, id: root.trip?.id ?? "" })
    }
    AppMenuSeparator {}
    AppMenuItem {
        visible: (root.trip?.ownName ?? "") !== ""
        iconName: "minus"
        text: qsTr("Remove own name")
        onTriggered: root.actions.removeName(root.trip)
    }
    AppMenuItem {
        iconName: root.trip?.hidden ? "eye" : "eye-off"
        text: root.trip?.hidden ? qsTr("Show trip") : qsTr("Hide trip")
        onTriggered: root.actions.toggleHidden(root.trip)
    }
}
