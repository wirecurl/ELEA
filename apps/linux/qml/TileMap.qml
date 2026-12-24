pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Effects
import QtLocation
import QtPositioning
import Elea

// A map to move and zoom with the mouse, a touchpad or by touch, with the credit its tiles ask for. It shows nothing but
// what is put on it; the tiles are a map of their own below, so that others can take their place and those of
// OpenStreetMap can lose their colour.
Map {
    id: map

    // Where the tiles come from, up to "{z}/{x}/{y}.png".
    required property string tiles
    // Qt keeps the tiles on disk where all apps of the user do. When they are kept where they come from, it is given
    // this empty directory instead and leaves it empty.
    property string emptyCache: ""
    // The map of an Elea account: its server draws the tiles, quiet and dark, and names the places from GeoNames.
    property bool onElea: false
    // Whether the user has moved it since it opened, not whether it has moved by itself.
    property bool moved: false

    // Where the wheel is taking the zoom, around the point under the pointer.
    property real zoomTarget: 0
    property point zoomAnchor
    property geoCoordinate zoomAnchorCoordinate
    property geoCoordinate pinchCoordinate

    // Moves to show the region the user chose, as fitViewportToGeoShape() does in one jump.
    function flyTo(region, margin) {
        map.moved = true
        // A copy: map.center itself would follow the map.
        const center = QtPositioning.coordinate(map.center.latitude, map.center.longitude)
        const zoom = map.zoomLevel
        map.fitViewportToGeoShape(region, margin)
        flight.plan(center, zoom, map.center, map.zoomLevel)
        map.zoomLevel = zoom
        map.center = center
        glide.stop()
        flightAnimation.restart()
    }

    function panBy(dx, dy) {
        map.moved = true
        map.pan(dx, dy)
    }

    function zoomBy(levels, position) {
        map.moved = true
        flightAnimation.stop()
        if (!glide.running)
            map.zoomTarget = map.zoomLevel
        map.zoomTarget = Math.max(map.minimumZoomLevel, Math.min(map.maximumZoomLevel, map.zoomTarget + levels))
        map.zoomAnchor = position
        map.zoomAnchorCoordinate = map.toCoordinate(position, false)
        glide.start()
    }

    // The tiles stop there by themselves, which this map, having none, does not.
    function stayInWorld() {
        if (map.zoomLevel < map.minimumZoomLevel)
            map.zoomLevel = map.minimumZoomLevel
    }

    function stopMoving() {
        glide.stop()
        flightAnimation.stop()
        fling.stop()
    }

    copyrightsVisible: false
    color: "transparent"
    plugin: Plugin { name: "itemsoverlay" }
    onVisibleChanged: if (!map.visible) map.moved = false
    onZoomLevelChanged: map.stayInWorld()
    onMinimumZoomLevelChanged: map.stayInWorld()

    // Qt gives a map its tiles once and for all, so others, as for another screen, need another map.
    Repeater {
        model: [map.tiles]
        delegate: ground
    }

    Component {
        id: ground

        Map {
            id: drawn
            objectName: "ground"
            required property string modelData
            z: -1
            anchors.fill: parent
            // The map above takes the gestures.
            enabled: false
            center: map.center
            zoomLevel: map.zoomLevel
            copyrightsVisible: false
            color: map.onElea ? Theme.mapLand : Theme.control
            plugin: map.emptyCache !== "" ? passing : keeping
            // The custom host serves the last map type.
            activeMapType: supportedMapTypes[supportedMapTypes.length - 1]
            layer.enabled: !map.onElea
            layer.effect: MultiEffect {
                autoPaddingEnabled: false
                // Keeps 35 %, so that the photos on the map stand out.
                saturation: -0.65
            }
            // Not bound to it, or the map would lose its zoom level while there is none.
            onMinimumZoomLevelChanged: map.minimumZoomLevel = minimumZoomLevel
            onMaximumZoomLevelChanged: map.maximumZoomLevel = maximumZoomLevel

            TilePlugin { id: keeping; tiles: drawn.modelData }

            TilePlugin {
                id: passing
                tiles: drawn.modelData
                PluginParameter { name: "osm.mapping.cache.disk.size"; value: 0 }
                // Or it would clear the directory of all apps down to that size.
                PluginParameter { name: "osm.mapping.cache.directory"; value: map.emptyCache }
            }
        }
    }

    FrameAnimation {
        id: glide
        onTriggered: {
            const left = map.zoomTarget - map.zoomLevel
            if (Math.abs(left) < 0.002) {
                map.zoomLevel = map.zoomTarget
                stop()
            } else {
                map.zoomLevel += left * (1 - Math.exp(-glide.frameTime * 14))
            }
            map.alignCoordinateToPoint(map.zoomAnchorCoordinate, map.zoomAnchor)
        }
    }

    MapFlight {
        id: flight
        onChanged: {
            map.zoomLevel = flight.zoomLevel
            map.center = flight.center
        }
    }

    NumberAnimation {
        id: flightAnimation
        target: flight
        property: "progress"
        from: 0
        to: 1
        duration: 550
        easing.type: Easing.InOutCubic
    }

    // A wheel zooms; a touchpad moves the map as it scrolls a page and zooms when pinched.
    // Touchpads report gesture phases; wheels don't, even high-resolution ones.
    WheelHandler {
        id: wheelZoom
        target: null
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        onWheel: event => {
            const touchpad = event.phase !== Qt.NoScrollPhase
            if (touchpad && !(event.modifiers & Qt.ControlModifier)) {
                map.stopMoving()
                map.panBy(-event.pixelDelta.x, -event.pixelDelta.y)
            } else {
                map.zoomBy(touchpad ? event.pixelDelta.y / 120 : event.angleDelta.y / 120 * 0.6, wheelZoom.point.position)
            }
        }
    }

    // The handler above sees only what moves up or down; this one the rest of a touchpad.
    WheelHandler {
        target: null
        orientation: Qt.Horizontal
        acceptedDevices: PointerDevice.TouchPad
        onWheel: event => {
            if (event.phase === Qt.NoScrollPhase || event.pixelDelta.y !== 0 || event.angleDelta.y !== 0)
                return
            map.stopMoving()
            map.panBy(-event.pixelDelta.x, 0)
        }
    }

    PinchHandler {
        id: pinch
        target: null
        rotationAxis.enabled: false
        grabPermissions: PointerHandler.TakeOverForbidden
        onActiveChanged: {
            if (pinch.active) {
                map.stopMoving()
                map.pinchCoordinate = map.toCoordinate(pinch.centroid.position, false)
            }
        }
        onScaleChanged: delta => {
            map.moved = true
            map.zoomLevel += Math.log2(delta)
            map.alignCoordinateToPoint(map.pinchCoordinate, pinch.centroid.position)
        }
    }

    DragHandler {
        id: drag
        target: null
        onTranslationChanged: delta => map.panBy(-delta.x, -delta.y)
        onActiveChanged: {
            if (drag.active)
                map.stopMoving()
            else
                fling.launch(drag.centroid.velocity)
        }
    }

    TapHandler {
        onDoubleTapped: eventPoint => map.zoomBy(1, eventPoint.position)
    }

    // Carries a drag on after the release, slowing down.
    FrameAnimation {
        id: fling
        property vector2d velocity

        function launch(velocity) {
            fling.velocity = Qt.vector2d(velocity.x, velocity.y)
            if (fling.velocity.length() > 60)
                fling.start()
        }

        onTriggered: {
            map.pan(-fling.velocity.x * fling.frameTime, -fling.velocity.y * fling.frameTime)
            fling.velocity = fling.velocity.times(Math.exp(-fling.frameTime * 5))
            if (fling.velocity.length() < 20)
                fling.stop()
        }
    }

    component TilePlugin: Plugin {
        id: plugin
        required property string tiles
        name: "osm"
        // The tile servers ask every app to name itself and refuse those that do not.
        PluginParameter { name: "osm.useragent"; value: Qt.application.name + "/" + Qt.application.version }
        PluginParameter { name: "osm.mapping.providersrepository.disabled"; value: true }
        PluginParameter { name: "osm.mapping.custom.host"; value: plugin.tiles }
        // Qt keeps about one screen of tiles by default, so zooming back out loaded them all again.
        PluginParameter { name: "osm.mapping.cache.memory.size"; value: 64 * 1024 * 1024 }
        PluginParameter { name: "osm.mapping.cache.texture.size"; value: 128 * 1024 * 1024 }
    }

    MapCredit {
        objectName: "credit"
        z: 1
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: 8
        onElea: map.onElea
        folded: map.moved
    }
}
