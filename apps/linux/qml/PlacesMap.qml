pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Effects
import QtLocation
import QtPositioning
import Elea

// The places on a map. Places that would overlap share a pin with the cover of the most
// photographed one; choosing such a pin zooms in until they part.
Item {
    id: root

    // As PhotoLibrary lists them.
    property alias places: clusters.places
    readonly property bool located: clusters.region.isValid
    // Where the tiles come from, up to "{z}/{x}/{y}.png".
    required property string tiles
    // Qt keeps the tiles on disk where all apps of the user do. When they are kept where they come from, it is given
    // this empty directory instead and leaves it empty.
    property string emptyCache: ""
    // Whether the names of the places come from GeoNames, which is credited beside the map's tiles.
    property bool fromGeoNames: false
    property bool fitted: false

    signal placeChosen(string city)

    function fit() {
        if (fitted || !located || !map.mapReady || map.width <= 0 || map.height <= 0)
            return
        map.fitViewportToGeoShape(clusters.region, 80)
        fitted = true
    }

    function choose(cluster) {
        if (cluster.cities.length === 1 || map.zoomLevel >= map.maximumZoomLevel - 1)
            root.placeChosen(cluster.cities[0])
        else
            map.flyTo(cluster.region, 120)
    }

    onLocatedChanged: fit()
    onWidthChanged: fit()
    onHeightChanged: fit()

    PlaceClusters {
        id: clusters
        zoomLevel: map.zoomLevel
        spacing: 76
    }

    component TilePlugin: Plugin {
        name: "osm"
        // The tile servers ask every app to name itself and refuse those that do not.
        PluginParameter { name: "osm.useragent"; value: Qt.application.name + "/" + Qt.application.version }
        PluginParameter { name: "osm.mapping.providersrepository.disabled"; value: true }
        PluginParameter { name: "osm.mapping.custom.host"; value: root.tiles }
        // Qt keeps about one screen of tiles by default, so zooming back out loaded them all again.
        PluginParameter { name: "osm.mapping.cache.memory.size"; value: 64 * 1024 * 1024 }
        PluginParameter { name: "osm.mapping.cache.texture.size"; value: 128 * 1024 * 1024 }
    }

    TilePlugin { id: keeping }

    TilePlugin {
        id: passing
        PluginParameter { name: "osm.mapping.cache.disk.size"; value: 0 }
        // Or it would clear the directory of all apps down to that size.
        PluginParameter { name: "osm.mapping.cache.directory"; value: root.emptyCache }
    }

    Map {
        id: map

        // Where the wheel is taking the zoom, around the point under the pointer.
        property real zoomTarget: 0
        property point zoomAnchor
        property geoCoordinate zoomAnchorCoordinate
        property geoCoordinate pinchCoordinate

        // Moves to show the region, as fitViewportToGeoShape() does in one jump.
        function flyTo(region, margin) {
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

        function zoomBy(levels, position) {
            flightAnimation.stop()
            if (!glide.running)
                map.zoomTarget = map.zoomLevel
            map.zoomTarget = Math.max(map.minimumZoomLevel, Math.min(map.maximumZoomLevel, map.zoomTarget + levels))
            map.zoomAnchor = position
            map.zoomAnchorCoordinate = map.toCoordinate(position, false)
            glide.start()
        }

        function stopMoving() {
            glide.stop()
            flightAnimation.stop()
            fling.stop()
        }

        anchors.fill: parent
        copyrightsVisible: false
        color: Theme.control
        plugin: root.emptyCache !== "" ? passing : keeping
        // The custom host serves the last map type.
        activeMapType: supportedMapTypes[supportedMapTypes.length - 1]
        onMapReadyChanged: root.fit()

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
                    map.pan(-event.pixelDelta.x, -event.pixelDelta.y)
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
                map.pan(-event.pixelDelta.x, 0)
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
                map.zoomLevel += Math.log2(delta)
                map.alignCoordinateToPoint(map.pinchCoordinate, pinch.centroid.position)
            }
        }

        DragHandler {
            id: drag
            target: null
            onTranslationChanged: delta => map.pan(-delta.x, -delta.y)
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
    }

    MapItemView {
        parent: map
        model: clusters.clusters

        delegate: MapQuickItem {
            id: pin
            required property var modelData
            coordinate: pin.modelData.coordinate
            anchorPoint: Qt.point(sourceItem.width / 2, sourceItem.height / 2)

            sourceItem: AbstractButton {
                id: button
                width: 64
                height: 64
                hoverEnabled: true
                scale: button.hovered ? 1.08 : 1
                Behavior on scale { NumberAnimation { duration: Theme.fast } }
                Accessible.name: button.ToolTip.text
                ToolTip.visible: button.hovered
                ToolTip.delay: 400
                ToolTip.text: pin.modelData.cities.length > 3
                              ? qsTr("%1 and %Ln more", "", pin.modelData.cities.length - 3).arg(pin.modelData.cities.slice(0, 3).join(", "))
                              : pin.modelData.cities.join(", ")
                onClicked: root.choose(pin.modelData)

                contentItem: Item {
                    Rectangle {
                        id: frame
                        anchors.fill: parent
                        radius: 14
                        color: "#ffffff"
                        layer.enabled: true
                        layer.effect: MultiEffect {
                            shadowEnabled: true
                            shadowBlur: 0.6
                            shadowOpacity: 0.45
                            shadowVerticalOffset: 2
                        }
                    }

                    RoundedImage {
                        anchors.fill: parent
                        anchors.margins: 3
                        radius: frame.radius - 3
                        placeholder: "#d4d4d8"
                        source: "image://asset/" + pin.modelData.cover + "/small"
                        sourceSize: Qt.size(160, 160)
                    }

                    Rectangle {
                        anchors.horizontalCenter: parent.right
                        anchors.horizontalCenterOffset: -6
                        anchors.verticalCenter: parent.top
                        anchors.verticalCenterOffset: 6
                        width: Math.max(height, count.implicitWidth + 12)
                        height: 22
                        radius: height / 2
                        color: Theme.accent

                        Label {
                            id: count
                            anchors.centerIn: parent
                            text: pin.modelData.count.toLocaleString(Qt.locale(), "f", 0)
                            color: "#ffffff"
                            font.pixelSize: 12
                            font.weight: Font.Bold
                        }
                    }
                }
            }
        }
    }

    Row {
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: 8
        spacing: 6

        PlaceNamesCredit {
            visible: root.fromGeoNames
            padding: 6
            leftPadding: 10
            rightPadding: 10
            color: "#202020"
            pixelSize: 11
            background: Rectangle {
                radius: height / 2
                color: Qt.rgba(1, 1, 1, 0.8)
            }
        }

        AbstractButton {
            id: attribution
            padding: 6
            leftPadding: 10
            rightPadding: 10
            hoverEnabled: true
            onClicked: Qt.openUrlExternally("https://www.openstreetmap.org/copyright")
            contentItem: Label {
                text: qsTr("© OpenStreetMap contributors")
                color: "#202020"
                font.pixelSize: 11
                font.underline: attribution.hovered
            }
            background: Rectangle {
                radius: height / 2
                color: Qt.rgba(1, 1, 1, 0.8)
            }
        }
    }
}
