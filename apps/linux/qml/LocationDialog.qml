pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import QtPositioning
import Elea

// Corrects where photos were taken: a place found by its name, a pin on the map, or nowhere.
AppDialog {
    id: root

    required property Corrections corrections
    // Untyped: QML has no type for the 64-bit keys.
    property var keys: []
    // Why the last try failed; empty while nothing did.
    property string failure
    readonly property bool single: root.keys.length === 1
    // What one alone has so far; for several nobody asked.
    readonly property bool ready: !root.single || info.status === AssetInfo.Ready
    // Where the user put the pin, and the name of that place when it was found by it.
    property geoCoordinate chosen
    property string chosenPlace

    function ask(keys: var) {
        root.keys = keys
        root.chosen = QtPositioning.coordinate()
        root.chosenPlace = ""
        search.text = ""
        info.key = -1
        info.key = root.single ? keys[0] : -1
        map.showWorld()
        root.open()
    }

    function choose(place: var) {
        root.chosen = place.coordinate
        root.chosenPlace = place.label
        search.text = ""
        map.goTo(place.coordinate)
    }

    title: qsTr("Adjust location")
    acceptText: qsTr("Save")
    acceptable: root.ready && root.chosen.isValid && !root.busy
    waits: true
    busy: root.corrections.busy
    onOpened: field.forceActiveFocus()
    onApplied: root.corrections.setLocation(root.keys, root.chosen)

    AssetInfo {
        id: info
        library: Library
        onChanged: {
            if (root.visible && info.status === AssetInfo.Ready && info.coordinate.isValid && !root.chosen.isValid)
                map.goTo(info.coordinate)
        }
    }

    PlaceSearch {
        id: search
        objectName: "search"
        library: Library
    }

    component Note: Label {
        Layout.fillWidth: true
        visible: text !== ""
        wrapMode: Text.Wrap
        color: Theme.secondaryText
        font.pixelSize: 13
    }

    contentItem: ColumnLayout {
        spacing: 12

        Label {
            Layout.fillWidth: true
            Layout.preferredWidth: 540
            text: root.single ? qsTr("Search for a place or put a pin on the map. The file itself stays as it is.")
                              : qsTr("Set where %Ln item(s) were taken. The files themselves stay as they are.", "", root.keys.length)
            wrapMode: Text.Wrap
            color: Theme.secondaryText
            font.pixelSize: 14
        }

        TextField {
            id: field
            objectName: "field"
            Layout.fillWidth: true
            font.pixelSize: 14
            // As long as the server takes.
            maximumLength: 100
            placeholderText: qsTr("City or town, such as Basel")
            text: search.text
            Accessible.name: qsTr("Search for a place")
            onTextEdited: {
                list.currentIndex = 0
                search.text = text
            }
            Keys.onDownPressed: list.incrementCurrentIndex()
            Keys.onUpPressed: list.decrementCurrentIndex()
            Keys.onEscapePressed: event => {
                event.accepted = search.text !== ""
                search.text = ""
            }
            Keys.onReturnPressed: field.take()
            Keys.onEnterPressed: field.take()

            // Enter takes a place first and saves it second.
            function take() {
                if (search.status === PlaceSearch.Ready && list.currentIndex >= 0 && list.currentIndex < search.places.length)
                    root.choose(search.places[list.currentIndex])
                else if (search.text === "" && root.acceptable)
                    root.applied()
            }

            Popup {
                id: found
                objectName: "found"
                y: field.height + 4
                width: field.width
                padding: 6
                visible: field.activeFocus && search.status !== PlaceSearch.None
                // The field keeps the keys.
                closePolicy: Popup.NoAutoClose
                background: Rectangle {
                    radius: 12
                    color: Theme.surface
                    border.width: 1
                    border.color: Theme.surfaceBorder
                }
                contentItem: ColumnLayout {
                    ListView {
                        id: list
                        Layout.fillWidth: true
                        Layout.preferredHeight: Math.min(contentHeight, 240)
                        visible: count > 0
                        clip: true
                        boundsBehavior: Flickable.StopAtBounds
                        model: search.places
                        ScrollBar.vertical: ScrollBar {}

                        delegate: ItemDelegate {
                            required property var modelData
                            required property int index
                            width: ListView.view.width
                            focusPolicy: Qt.NoFocus
                            highlighted: ListView.isCurrentItem
                            text: modelData.label
                            font.pixelSize: 14
                            onClicked: root.choose(modelData)
                        }
                    }
                    Label {
                        Layout.fillWidth: true
                        Layout.margins: 8
                        visible: list.count === 0
                        text: search.status === PlaceSearch.Failed ? Library.describeLive(search.problem)
                              : search.status === PlaceSearch.Ready ? qsTr("No place found") : qsTr("Searching…")
                        wrapMode: Text.Wrap
                        color: Theme.secondaryText
                        font.pixelSize: 14
                    }
                }
            }
        }

        PinMap {
            id: map
            objectName: "map"
            Layout.fillWidth: true
            Layout.preferredHeight: Math.max(150, Math.min(300, (root.parent?.height ?? 0) - 470))
            tiles: Library.mapTiles()
            // The library keeps those of an Elea account, so signing out removes them.
            emptyCache: Library.emptyMapCache
            fromGeoNames: true
            pin: root.chosen.isValid ? root.chosen : info.coordinate
            onPlaced: at => {
                root.chosen = at
                root.chosenPlace = ""
            }

            IconButton {
                anchors.top: parent.top
                anchors.right: parent.right
                anchors.margins: 8
                iconName: "pin"
                color: "#202020"
                fill: Qt.rgba(1, 1, 1, 0.85)
                hoverFill: "#ffffff"
                tip: qsTr("Put the pin in the middle of the map")
                onClicked: map.placeInMiddle()
            }
        }

        BeforeAfter {
            Layout.fillWidth: true
            visible: root.ready
            outcomes: [{
                term: qsTr("Before and after"),
                before: !root.single ? qsTr("As it is now")
                        : [info.location, info.coordinates].filter(part => part !== "").join(" · ") || qsTr("No location"),
                after: [root.chosenPlace, info.coordinatesText(root.chosen)].filter(part => part !== "").join(" · ")
            }]
        }

        Note { text: root.single ? info.correctedLocation : "" }

        RowLayout {
            visible: root.ready && (!root.single || info.correctedLocation !== "" || info.coordinate.isValid)
            spacing: 8

            IconButton {
                fill: Theme.control
                visible: !root.single || info.correctedLocation !== ""
                enabled: !root.busy
                text: root.single ? qsTr("Use the file's value") : qsTr("Use the locations in the files")
                onClicked: root.corrections.resetLocation(root.keys)
            }
            IconButton {
                fill: Theme.control
                visible: !root.single || info.coordinate.isValid
                enabled: !root.busy
                text: root.single ? qsTr("Remove location") : qsTr("Remove locations")
                onClicked: root.corrections.removeLocation(root.keys)
            }
        }

        Note {
            text: root.failure !== "" ? root.failure
                  : root.single && info.status === AssetInfo.Failed ? Library.describeLive(info.problem) : ""
            color: Theme.danger
            Accessible.role: Accessible.AlertMessage
        }
    }
}
