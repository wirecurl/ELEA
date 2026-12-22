pragma ComponentBehavior: Bound
import QtQuick
import Elea

// The cities photos were taken in, on a map or as cards with the most photographed first.
CollectionPage {
    id: root

    readonly property bool showsMap: settings.map && map.located

    title: qsTr("Places")
    subtitle: qsTr("%Ln place(s)", "", Library.places.length)
    model: Library.places
    gridVisible: !root.showsMap
    underHeader: root.showsMap ? map : null
    emptyText: Library.backend === Library.Backend.Elea ? qsTr("%1 does not sort photos by place yet.").arg(Application.displayName)
                                                        : qsTr("Photos with a location appear here by city.")

    tools: SegmentedControl {
        visible: map.located
        options: [
            { value: 0, label: qsTr("Map") },
            { value: 1, label: qsTr("Grid") }
        ]
        current: settings.map ? 0 : 1
        onChosen: value => settings.map = value === 0
    }

    AppSettings {
        id: settings
        category: "places"
        property bool map: true
    }

    PlacesMap {
        id: map
        anchors.fill: parent
        // Beneath the header, which frosts it.
        z: -1
        visible: root.showsMap
        places: Library.places
        onPlaceChosen: city => root.opened(Assets.Place, city, city)
    }

    delegate: Card {
        id: place
        required property var modelData
        width: GridView.view.cellWidth
        source: "image://asset/" + place.modelData.cover + "/large"
        caption: place.modelData.city
        detail: [place.modelData.country, qsTr("%Ln item(s)", "", place.modelData.count)].filter(part => part !== "").join("  ·  ")
        onClicked: root.opened(Assets.Place, place.modelData.city, place.modelData.city)
    }
}
