pragma ComponentBehavior: Bound
import QtQuick
import Elea

// The trips the server found in the library, the latest first, with the hidden ones on request.
CollectionPage {
    id: root

    property bool showHidden: false
    readonly property var visited: Library.trips.filter(trip => !trip.hidden)
    readonly property int hiddenCount: Library.trips.length - root.visited.length

    // As TripActions tells it.
    signal toldOfTrip(string text, var undo)

    title: qsTr("Trips")
    subtitle: qsTr("%Ln trip(s)", "", root.visited.length)
    model: root.showHidden ? Library.trips : root.visited
    emptyText: root.hiddenCount > 0 ? qsTr("All trips are hidden.")
               : qsTr("What you took far from home, with at least one night away, becomes a trip by itself once enough is known of where home is.")

    tools: [
        IconButton {
            objectName: "hiddenButton"
            anchors.verticalCenter: parent?.verticalCenter
            visible: root.hiddenCount > 0
            iconName: "eye"
            fill: root.showHidden ? Theme.control : "transparent"
            tip: root.showHidden ? qsTr("Leave out hidden trips") : qsTr("Show %Ln hidden trip(s)", "", root.hiddenCount)
            onClicked: root.showHidden = !root.showHidden
        },
        LibraryFilterButton {
            anchors.verticalCenter: parent?.verticalCenter
            following: true
        }
    ]

    TripActions {
        id: tripActions
        onTold: (text, undo) => root.toldOfTrip(text, undo)
    }

    TripMenu {
        id: menu
        actions: tripActions
    }

    delegate: Card {
        id: trip
        required property var modelData
        width: GridView.view.cellWidth
        source: trip.modelData.cover
        iconName: "luggage"
        caption: trip.modelData.name
        detail: trip.modelData.days
        opacity: trip.modelData.hidden ? 0.5 : 1
        onClicked: root.opened(Assets.Trip, trip.modelData.id, caption)
        onMenuRequested: position => {
            menu.trip = trip.modelData
            menu.popup(trip, position)
        }
    }
}
