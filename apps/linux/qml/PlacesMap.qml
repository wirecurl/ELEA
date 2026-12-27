pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Effects
import QtLocation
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
    // As in TileMap.
    property string emptyCache: ""
    property bool onElea: false
    // How far other things reach over it from above and below, at most.
    property real covered: 0
    // Around the places it moves to, so that their pins show whole and clear of what covers it.
    readonly property real margin: root.covered + 56
    property bool fitted: false

    signal placeChosen(string city, string name)

    function fit() {
        if (fitted || !located || !map.mapReady || map.width <= 0 || map.height <= 0)
            return
        map.fitViewportToGeoShape(clusters.region, root.margin)
        fitted = true
    }

    function choose(cluster) {
        if (cluster.names.length === 1 || map.zoomLevel >= map.maximumZoomLevel - 1)
            root.placeChosen(cluster.city, cluster.names[0])
        else
            map.flyTo(cluster.region, root.margin)
    }

    onLocatedChanged: fit()
    onWidthChanged: fit()
    onHeightChanged: fit()

    PlaceClusters {
        id: clusters
        zoomLevel: map.zoomLevel
        spacing: 76
    }

    TileMap {
        id: map
        anchors.fill: parent
        tiles: root.tiles
        emptyCache: root.emptyCache
        onElea: root.onElea
        onMapReadyChanged: root.fit()
    }

    MapItemView {
        parent: map
        model: clusters.clusters

        delegate: MapQuickItem {
            id: pin
            required property var modelData
            // By default it fades away as the map shows more of the world.
            autoFadeIn: false
            coordinate: pin.modelData.coordinate
            anchorPoint: Qt.point(sourceItem.width / 2, sourceItem.height / 2)

            sourceItem: AbstractButton {
                id: button
                objectName: "place"
                width: 64
                height: 64
                hoverEnabled: true
                scale: button.hovered ? 1.08 : 1
                Behavior on scale { NumberAnimation { duration: Theme.fast } }
                Accessible.name: button.ToolTip.text
                ToolTip.visible: button.hovered
                ToolTip.delay: 400
                ToolTip.text: pin.modelData.names.length > 3
                              ? qsTr("%1 and %Ln more", "", pin.modelData.names.length - 3).arg(pin.modelData.names.slice(0, 3).join(", "))
                              : pin.modelData.names.join(", ")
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
                        source: Library.imageSource(pin.modelData.cover, "small")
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

                        AppLabel {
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
}
