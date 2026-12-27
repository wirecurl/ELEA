import QtQuick
import Elea

// What a user says of their trips, with the dialog that asks for a name. A trip is a map as in Library.trips.
Item {
    id: root

    // What was done, and the function that takes it back.
    signal told(string text, var undo)

    function askName(trip: var) {
        dialog.trip = trip
        dialog.name = trip.ownName
        dialog.open()
    }

    function removeName(trip: var) {
        if (Library.renameTrip(trip.id, ""))
            root.told(qsTr("Name removed"), () => Library.renameTrip(trip.id, trip.ownName))
    }

    function toggleHidden(trip: var) {
        if (Library.hideTrip(trip.id, !trip.hidden))
            root.told(trip.hidden ? qsTr("Trip shown again") : qsTr("Trip hidden. Its photos stay where they are."),
                      () => Library.hideTrip(trip.id, trip.hidden))
    }

    NameDialog {
        id: dialog
        property var trip: null
        title: qsTr("What is the trip called?")
        acceptText: qsTr("Save")
        onChosen: name => Library.renameTrip(dialog.trip.id, name)
    }
}
