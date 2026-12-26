pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// The text in the photo of the viewer: bright on it once asked for, until the viewer closes, to select, copy and open
// its links, and with it the QR codes, to see what they say. After a search the words found are marked until the text
// is put away.
Item {
    id: root

    required property Viewer photoViewer
    // The search the photo was found by; empty for none.
    property string find
    // Immich reads no text.
    property bool onElea: Library.backend === Library.Backend.Elea
    property string copyKey
    property string allKey
    property bool reducedMotion: Application.styleHints.accessibility.motionPreference === Qt.ReducedMotion

    readonly property bool offered: root.onElea && root.photoViewer.active && !root.photoViewer.video
                                    && !root.photoViewer.albumOnly && (letters.there || letters.hasCodes)
    readonly property bool offersText: root.offered && letters.there
    readonly property bool offersCodes: root.offered && letters.hasCodes
    property bool asked: false
    property bool putAway: false
    readonly property bool shown: root.asked && root.offered
    // Not on the way into the viewer or out of it, nor over the motion of a Live Photo.
    readonly property bool still: root.photoViewer.settled || root.photoViewer.originalShown
    readonly property bool legible: root.shown && root.still && letters.lines.length > 0
    // Whether the keys that select and copy are for the text.
    readonly property bool selectable: root.shown && letters.there
    readonly property alias hasSelection: letters.hasSelection

    signal told(string text)

    function toggle() {
        if (!root.offered)
            return
        root.putAway = root.asked
        root.asked = !root.asked
    }

    function selectAll() {
        letters.selectAll()
    }

    function clearSelection() {
        letters.clearSelection()
    }

    function copy() {
        if (!letters.hasSelection)
            return
        letters.copySelected()
        root.told(qsTr("Text copied"))
    }

    function copyAll() {
        letters.copyAll()
        root.told(qsTr("Text copied"))
    }

    // Tells what a QR code says.
    function read(text: string) {
        codeDialog.active = true
        const dialog = codeDialog.item as CodeDialog
        dialog.code = text
        dialog.open()
    }

    Connections {
        target: root.photoViewer
        function onActiveChanged() {
            root.asked = false
            root.putAway = false
        }
    }

    // A strip as PhotoText gives it, that much larger on every side.
    component Strip: Rectangle {
        id: strip
        required property var modelData
        property real pad: 0
        readonly property real scaling: letters.photo.width
        x: letters.photo.x + strip.modelData.x * strip.scaling - strip.pad
        y: letters.photo.y + strip.modelData.y * strip.scaling - strip.pad
        width: strip.modelData.width * strip.scaling + 2 * strip.pad
        height: strip.modelData.height * strip.scaling + 2 * strip.pad
        rotation: strip.modelData.turn
        antialiasing: true
    }

    // A press beside the text; one on it does not get here.
    PointHandler {
        enabled: letters.hasSelection
        acceptedButtons: Qt.LeftButton
        onActiveChanged: if (active) letters.clearSelection()
    }

    Item {
        id: stage
        // What of the photo is seen while it is zoomed in.
        x: root.photoViewer.target.x
        y: root.photoViewer.target.y
        width: root.photoViewer.target.width
        height: root.photoViewer.target.height
        clip: true
        visible: root.still

        Item {
            id: litLines
            anchors.fill: parent
            // The veil alone shows it.
            visible: veil.visible

            Repeater {
                model: letters.lines
                Strip {
                    pad: modelData.height * scaling * 0.15
                    radius: pad
                }
            }
            Repeater {
                model: letters.codes
                Strip {
                    pad: modelData.height * scaling * 0.04
                    radius: 6
                }
            }
        }

        ShaderEffect {
            id: veil
            objectName: "veil"
            anchors.fill: parent
            property Item lit: ShaderEffectSource {
                sourceItem: litLines
                hideSource: true
            }
            property real darkness: 0.7
            fragmentShader: "qrc:/shaders/veil.frag.qsb"
            opacity: root.shown ? 1 : 0
            visible: opacity > 0 && (letters.lines.length > 0 || letters.codes.length > 0)
            Behavior on opacity {
                enabled: !root.reducedMotion
                NumberAnimation { duration: Theme.fast }
            }
        }

        Repeater {
            model: root.asked || !root.putAway ? letters.found : []
            Strip {
                objectName: "foundWord"
                pad: 1
                radius: 2
                color: Qt.alpha(Theme.found, 0.3)
                border.width: 1.5
                border.color: Theme.found
            }
        }

        PhotoText {
            id: letters
            objectName: "photoText"
            anchors.fill: parent
            library: Library
            key: root.onElea && root.photoViewer.active && !root.photoViewer.video && root.photoViewer.key !== ""
                 ? Number(root.photoViewer.key) : -1
            find: root.find
            original: root.photoViewer.originalShown
            photo: Qt.rect(root.photoViewer.photoRect.x - stage.x, root.photoViewer.photoRect.y - stage.y,
                           root.photoViewer.photoRect.width, root.photoViewer.photoRect.height)
            readable: root.legible
            onMenuRequested: (position, address) => {
                textMenu.address = address
                textMenu.popup(letters, position)
            }

            HoverHandler {
                id: pointer
                readonly property string address: pointer.hovered ? letters.linkAt(pointer.point.position) : ""
                cursorShape: pointer.address !== "" ? Qt.PointingHandCursor : Qt.IBeamCursor
            }

            Accessible.role: Accessible.StaticText
            Accessible.ignored: !root.legible
            Accessible.name: qsTr("Text in the photo")
            Accessible.description: letters.text
        }

        Repeater {
            model: root.legible ? letters.links : []
            Strip {
                id: link
                objectName: "textLink"
                readonly property string address: link.modelData.address
                radius: 2
                color: Qt.alpha(Theme.accent, pointer.address === link.address ? 0.35 : 0.2)
                border.width: link.activeFocus ? 2 : 0
                border.color: Theme.text
                activeFocusOnTab: true
                // Return opens it instead of what the page has on the key.
                Keys.onShortcutOverride: event => {
                    event.accepted = [Qt.Key_Return, Qt.Key_Enter].includes(event.key)
                }
                Keys.onReturnPressed: letters.open(link.address)
                Keys.onEnterPressed: letters.open(link.address)

                Accessible.role: Accessible.Link
                Accessible.name: link.modelData.text
                Accessible.focusable: true
                Accessible.onPressAction: letters.open(link.address)

                Rectangle {
                    anchors.bottom: parent.bottom
                    width: parent.width
                    height: 2
                    antialiasing: true
                    color: Theme.accent
                }
            }
        }

        Repeater {
            model: root.shown && root.still ? letters.codes : []
            Strip {
                id: frame
                // The most letters that are read out.
                readonly property int spoken: 80
                pad: modelData.height * scaling * 0.04
                color: "transparent"

                AbstractButton {
                    id: codeButton
                    objectName: "photoCode"
                    anchors.fill: parent
                    text: frame.modelData.text
                    focusPolicy: Qt.TabFocus
                    Accessible.name: qsTr("QR code: %1").arg(reading.leads ? reading.host : reading.shown.slice(0, frame.spoken))
                    onClicked: root.read(frame.modelData.text)
                    // Return tells what it says instead of what the page has on the key.
                    Keys.onShortcutOverride: event => {
                        event.accepted = [Qt.Key_Return, Qt.Key_Enter, Qt.Key_Space].includes(event.key)
                    }
                    Keys.onReturnPressed: root.read(frame.modelData.text)
                    Keys.onEnterPressed: root.read(frame.modelData.text)

                    CodeText {
                        id: reading
                        code: frame.modelData.text
                    }
                    HoverHandler { cursorShape: Qt.PointingHandCursor }

                    background: Rectangle {
                        radius: 6
                        antialiasing: true
                        color: codeButton.hovered ? Qt.alpha(Theme.accent, 0.2) : "transparent"
                        border.width: codeButton.visualFocus ? 5 : 3
                        border.color: codeButton.visualFocus ? Theme.text : Theme.accent
                    }
                }
            }
        }

        Repeater {
            model: letters.selected
            Strip {
                objectName: "selectedText"
                color: Qt.alpha(Theme.accent, 0.45)
            }
        }
    }

    // Made when first asked for, as every timeline has it.
    Loader {
        id: codeDialog
        active: false
        sourceComponent: CodeDialog { objectName: "codeDialog" }
    }

    AppMenu {
        id: textMenu
        objectName: "textMenu"
        property string address
        readonly property bool onLink: textMenu.address !== ""

        transformOrigin: Item.TopLeft

        AppMenuItem {
            visible: textMenu.onLink
            iconName: "open"
            text: qsTr("Open link")
            onTriggered: letters.open(textMenu.address)
        }
        AppMenuItem {
            visible: textMenu.onLink
            iconName: "link"
            text: qsTr("Copy link")
            onTriggered: {
                letters.copyAddress(textMenu.address)
                root.told(qsTr("Link copied"))
            }
        }
        AppMenuSeparator { visible: textMenu.onLink }
        AppMenuItem {
            enabled: letters.hasSelection
            iconName: "copy"
            text: qsTr("Copy")
            hint: root.copyKey
            onTriggered: root.copy()
        }
        AppMenuItem {
            iconName: "select"
            text: qsTr("Select all")
            hint: root.allKey
            onTriggered: root.selectAll()
        }
        AppMenuItem {
            iconName: "text"
            text: qsTr("Copy all text")
            onTriggered: root.copyAll()
        }
    }
}
