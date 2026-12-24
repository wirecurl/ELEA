import QtQuick
import QtLocation
import QtPositioning
import Elea

// A map to put a pin on: with a click, by dragging the pin, or with Enter in the middle once the arrow keys and plus
// and minus have moved the map there.
TileMap {
    id: root

    property geoCoordinate pin
    readonly property int step: 60

    signal placed(geoCoordinate at)

    // Close enough to tell the parts of a town.
    function goTo(at: geoCoordinate) {
        root.stopMoving()
        root.center = at
        root.zoomLevel = 12
    }

    function showWorld() {
        root.stopMoving()
        root.center = QtPositioning.coordinate(20, 0)
        root.zoomLevel = root.minimumZoomLevel
    }

    function placeInMiddle() {
        root.placed(QtPositioning.coordinate(root.center.latitude, root.center.longitude))
    }

    activeFocusOnTab: true
    Accessible.role: Accessible.Graphic
    Accessible.focusable: true
    Accessible.name: qsTr("Map for the pin. Click where it was taken, or move the map with the arrow keys, zoom with plus and minus, and put the pin in the middle with Enter.")
    Keys.onLeftPressed: root.panBy(-root.step, 0)
    Keys.onRightPressed: root.panBy(root.step, 0)
    Keys.onUpPressed: root.panBy(0, -root.step)
    Keys.onDownPressed: root.panBy(0, root.step)
    Keys.onReturnPressed: root.placeInMiddle()
    Keys.onEnterPressed: root.placeInMiddle()
    Keys.onPressed: event => {
        const levels = event.text === "+" || event.text === "=" ? 1 : event.text === "-" ? -1 : 0
        if (levels === 0)
            return
        root.zoomBy(levels, Qt.point(root.width / 2, root.height / 2))
        event.accepted = true
    }

    TapHandler {
        onTapped: eventPoint => {
            root.forceActiveFocus(Qt.MouseFocusReason)
            root.placed(root.toCoordinate(eventPoint.position, false))
        }
    }

    MapQuickItem {
        visible: root.pin.isValid
        // By default it is invisible while the map shows the whole world.
        autoFadeIn: false
        coordinate: root.pin
        anchorPoint: Qt.point(sourceItem.width / 2, sourceItem.height / 2)

        sourceItem: Rectangle {
            width: 28
            height: 28
            radius: 14
            color: Theme.accent
            border.width: 3
            border.color: "#ffffff"

            Rectangle {
                anchors.centerIn: parent
                width: 6
                height: 6
                radius: 3
                color: "#ffffff"
            }
        }

        HoverHandler { cursorShape: drag.active ? Qt.ClosedHandCursor : Qt.OpenHandCursor }

        DragHandler {
            id: drag
            property point start
            target: null
            // Or the map would move instead.
            grabPermissions: PointerHandler.TakeOverForbidden
            onActiveChanged: if (drag.active) drag.start = root.fromCoordinate(root.pin, false)
            onActiveTranslationChanged: {
                if (drag.active)
                    root.placed(root.toCoordinate(Qt.point(drag.start.x + drag.activeTranslation.x,
                                                           drag.start.y + drag.activeTranslation.y), false))
            }
        }
    }

    // Where the keys put the pin.
    Item {
        anchors.centerIn: parent
        visible: root.activeFocus

        Rectangle { anchors.centerIn: parent; width: 18; height: 2; color: Theme.text }
        Rectangle { anchors.centerIn: parent; width: 2; height: 18; color: Theme.text }
    }

    Rectangle {
        anchors.fill: parent
        visible: root.activeFocus
        color: "transparent"
        border.width: 2
        border.color: Theme.accent
    }
}
