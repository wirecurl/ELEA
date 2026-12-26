pragma Singleton
import QtQuick

// Colours and measures shared by every view.
QtObject {
    readonly property color text: "#ffffff"
    readonly property color secondaryText: Qt.rgba(1, 1, 1, 0.55)
    readonly property color tertiaryText: Qt.rgba(1, 1, 1, 0.38)
    readonly property color hairline: Qt.rgba(1, 1, 1, 0.08)
    // Around what opens a choice.
    readonly property color outline: Qt.rgba(1, 1, 1, 0.18)
    readonly property color control: Qt.rgba(1, 1, 1, 0.09)
    readonly property color controlHover: Qt.rgba(1, 1, 1, 0.14)
    readonly property color controlPressed: Qt.rgba(1, 1, 1, 0.2)
    // What a slider or a switch runs in.
    readonly property color track: Qt.rgba(1, 1, 1, 0.22)
    readonly property color trackHover: Qt.rgba(1, 1, 1, 0.3)
    // Menus and dialogs, raised above the page.
    readonly property color surface: "#1c1c20"
    readonly property color surfaceBorder: Qt.rgba(1, 1, 1, 0.1)
    // The map as the server draws it, in crates/map/src/style.rs, and buttons on it.
    readonly property color mapLand: "#2c2e30"
    readonly property color mapButton: Qt.rgba(0.11, 0.11, 0.125, 0.85)
    readonly property color accent: "#4c8dff"
    readonly property color favorite: "#ff5a6e"
    readonly property color danger: "#ff6159"
    // Words that were searched for, in photos and on them.
    readonly property color found: "#f6ce00"
    // The channels of a photo, in its histogram and its curves.
    readonly property color channelRed: "#f75d59"
    readonly property color channelGreen: "#57c665"
    readonly property color channelBlue: "#539af2"
    // Where a mask is on a photo.
    readonly property color maskArea: "#8cee0b2a"
    // Around white lines on a photo, so that they show on any.
    readonly property color lineEdge: Qt.rgba(0, 0, 0, 0.5)
    readonly property color viewerBackground: "#050506"
    readonly property real margin: 32
    readonly property real headerHeight: 76
    readonly property real dockHeight: 60
    // Below the dock.
    readonly property real dockMargin: 26
    // Corners of the pictures on cards; the timeline's tiles stay square.
    readonly property real pictureRadius: 12
    // Room the account button takes at the right end of every page header, and the bell beside it.
    readonly property real accountSpace: 58
    readonly property real noticesSpace: 50
    readonly property int fast: 180
    readonly property int slow: 260

    // What sliders of colour go between.
    readonly property list<color> temperatures: [wheel(215, 0.7), wheel(0, 0), wheel(45, 0.8)]
    readonly property list<color> tints: [wheel(120, 0.6), wheel(0, 0), wheel(300, 0.6)]

    // The ground of pages without photos to shade it, as a library of everyday photos shades it, so
    // every page sits on about the same ground.
    readonly property color plainGround: ground(Qt.rgba(0.45, 0.45, 0.45, 1))

    // The ground behind the photos takes on a dark shade of what is in view.
    function ground(ambient) {
        return Qt.rgba(0.025 + ambient.r * 0.2, 0.025 + ambient.g * 0.2, 0.03 + ambient.b * 0.2, 1)
    }

    // A colour of the wheel, mixed with grey as `part` says.
    function wheel(degrees, part) {
        const pure = Qt.hsva(((degrees % 360) + 360) % 360 / 360, 1, 1, 1)
        const mixed = channel => 0.55 + (channel - 0.55) * part
        return Qt.rgba(mixed(pure.r), mixed(pure.g), mixed(pure.b), 1)
    }

    function icon(name) {
        return "qrc:/qt/qml/Elea/icons/" + name + ".svg"
    }
}
