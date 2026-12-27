import QtQuick
import QtQuick.Controls.Basic
import Elea

// Whose map it is, small in its corner, and all about it once asked. OpenMapTiles and OpenStreetMap want their names to
// be seen without asking until the user moves the map.
IconButton {
    id: root

    // As in TileMap.
    property bool onElea: false
    // Only the icon stays.
    property bool folded: false
    property bool reducedMotion: Application.styleHints.accessibility.motionPreference === Qt.ReducedMotion

    component Source: AppMenuItem {
        required property string link
        hint: "↗"
        onTriggered: Qt.openUrlExternally(link)
    }

    implicitHeight: 24
    // Around the icon alone it is round.
    leftPadding: name.width + rightPadding
    rightPadding: (height - icon.width) / 2
    display: AbstractButton.IconOnly
    iconName: "info"
    icon.width: 13
    icon.height: 13
    text: root.onElea ? "© OpenMapTiles © OpenStreetMap" : "© OpenStreetMap"
    font.pixelSize: 11
    font.weight: Font.Normal
    color: root.onElea ? Theme.text : "#202020"
    fill: root.onElea ? Theme.mapButton : Qt.rgba(1, 1, 1, 0.85)
    hoverFill: root.onElea ? Theme.surface : "#ffffff"
    tip: qsTr("About this map")
    ToolTip.visible: hovered && !about.visible
    Accessible.name: root.text + ", " + root.tip
    onClicked: about.open()

    Item {
        id: name
        objectName: "name"
        x: root.rightPadding
        width: root.folded ? 0 : label.width
        height: parent.height
        opacity: root.folded ? 0 : 1
        clip: true
        Behavior on width {
            enabled: !root.reducedMotion
            NumberAnimation { duration: Theme.slow; easing.type: Easing.OutCubic }
        }
        Behavior on opacity {
            enabled: !root.reducedMotion
            NumberAnimation { duration: Theme.slow; easing.type: Easing.OutCubic }
        }

        AppLabel {
            id: label
            anchors.verticalCenter: parent.verticalCenter
            leftPadding: 4
            rightPadding: 4
            text: root.text
            color: root.shownColor
            font: root.font
        }
    }

    AppMenu {
        id: about
        objectName: "about"
        x: root.width - width
        y: -height - 4
        // None of it may be cut off, in any language.
        width: Math.max(implicitWidth, ...Array.from({ length: count }, (_, row) => itemAt(row).implicitWidth + leftPadding + rightPadding))
        // A click beside it closes it and must not put a pin on the map as well.
        modal: true
        dim: false
        transformOrigin: Item.BottomRight

        Source {
            text: qsTr("© OpenStreetMap contributors")
            link: "https://www.openstreetmap.org/copyright"
        }
        Source {
            visible: root.onElea
            text: "© OpenMapTiles"
            link: "https://openmaptiles.org/"
        }
        Source {
            visible: root.onElea
            text: qsTr("Provided by OpenFreeMap")
            link: "https://openfreemap.org/"
        }
        Source {
            visible: root.onElea
            text: qsTr("Place names from GeoNames")
            link: "https://www.geonames.org/"
        }
        Source {
            visible: root.onElea
            text: qsTr("Licence of the names: CC BY 4.0")
            link: "https://creativecommons.org/licenses/by/4.0/"
        }
    }
}
