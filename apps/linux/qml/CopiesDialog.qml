pragma ComponentBehavior: Bound
import QtQuick
import Elea

// Asks how copies to pass on are to be. Stays open until the server took the order.
AppDialog {
    id: root

    required property Copying copying
    // What is copied, and how much of it is no plain photo. Untyped: QML has no type for the 64-bit keys.
    property var keys: []
    property int videos: 0
    property int livePhotos: 0

    // Whether several versions of a photo can be copied.
    property bool versioned: Library.copiesVersions
    readonly property alias versions: offered
    readonly property bool choosesVersions: offered.key >= 0 && offered.kept
    readonly property int copies: root.choosesVersions ? offered.ticked : root.keys.length
    readonly property bool single: root.copies === 1
    readonly property bool onlyVideos: root.videos === root.keys.length
    readonly property bool ordering: root.copying.status === Copying.Status.Ordering
    // As a segment tells it, 0 for full size.
    property int longestSide: 2048
    readonly property string problem: {
        if (root.copying.status !== Copying.Status.None)
            return ""
        const text = Library.describeLive(root.copying.problem)
        const tooMuch = [Library.Problem.ServerFull, Library.Problem.CopiesTooLarge].includes(root.copying.problem)
        return tooMuch && root.longestSide === 0 ? text + " " + qsTr("Or choose a smaller size. It takes far less space.") : text
    }

    // As the user wanted it last, but for the place, which nobody gives away without meaning to.
    function ask(keys: var, videos: int, livePhotos: int) {
        root.keys = keys
        root.videos = videos
        root.livePhotos = livePhotos
        offered.tickShown()
        // Among many it would be out of sight.
        tiles.currentIndex = offered.picked
        const last = root.copying.last()
        // A video has a single smaller size.
        root.longestSide = root.onlyVideos && last.longestSide > 0 ? 2048 : last.longestSide
        words.text = last.text
        writes.checked = false
        keepsPlace.checked = false
        root.open()
    }

    title: root.single ? qsTr("Copy to pass on") : qsTr("Copies to pass on")
    acceptText: root.single ? qsTr("Make copy") : qsTr("Make copies")
    acceptable: !root.ordering && root.copies > 0 && (!writes.checked || words.text.trim() !== "")
    waits: true
    onApplied: root.copying.order(root.keys, root.longestSide, keepsPlace.checked, writes.checked ? words.text.trim() : "",
                                   root.choosesVersions ? offered : null)
    onRejected: root.copying.cancel()

    PhotoVersions {
        id: offered
        library: Library
        key: root.versioned && root.keys.length === 1 && root.videos === 0 ? Number(root.keys[0]) : -1
        open: root.visible
    }

    component Hint: Paragraph {
        font.pixelSize: 13
    }

    contentItem: DialogScroll {
        id: scroll
        implicitWidth: 440
        room: root.parent.height

        Column {
            x: scroll.slack
            width: scroll.width
            spacing: 18
            enabled: !root.ordering

            Paragraph {
                text: qsTr("Without camera, caption and other details of the file. Only the time taken, artist and copyright stay.")
            }
            Column {
                width: parent.width
                spacing: 8
                visible: root.choosesVersions

                AppLabel {
                    text: qsTr("Versions")
                    color: Theme.text
                    font.pixelSize: 14
                    font.weight: Font.Medium
                }
                ListView {
                    id: tiles
                    objectName: "versionsToCopy"
                    width: parent.width
                    height: 104
                    orientation: ListView.Horizontal
                    spacing: 6
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds
                    highlightMoveDuration: 0
                    highlight: Rectangle {
                        objectName: "reached"
                        z: 1
                        visible: (tiles.currentItem as VersionTile)?.visualFocus ?? false
                        radius: 12
                        color: "transparent"
                        border.width: 2
                        border.color: Theme.accent
                    }
                    Accessible.role: Accessible.List
                    Accessible.name: qsTr("Versions")
                    model: offered
                    delegate: VersionTile {
                        id: tile

                        required property int index
                        required name
                        required picture
                        required property bool ticked
                        required property bool copiable

                        objectName: "copy" + tile.index
                        enabled: tile.copiable
                        chosen: tile.ticked
                        marked: tile.ticked
                        // The one before gives the focus up only once the next has it.
                        focusPolicy: ListView.isCurrentItem || tile.activeFocus ? Qt.StrongFocus : Qt.NoFocus
                        // The list hands the focus on without the reason that shows it.
                        onActiveFocusChanged: if (tile.focusReason === Qt.OtherFocusReason) tile.focusReason = Qt.TabFocusReason
                        onClicked: {
                            tile.forceActiveFocus(Qt.MouseFocusReason)
                            tiles.currentIndex = tile.index
                            offered.tick(tile.index)
                        }
                    }
                }
            }
            Column {
                width: parent.width
                spacing: 8

                AppLabel {
                    text: qsTr("Size")
                    color: Theme.text
                    font.pixelSize: 14
                    font.weight: Font.Medium
                }
                SegmentedControl {
                    objectName: "size"
                    current: root.longestSide
                    options: root.onlyVideos ? [{ value: 2048, label: qsTr("Light version") }, { value: 0, label: qsTr("Full size") }]
                                             : [{ value: 2048, label: qsTr("%1 pixels").arg(2048) },
                                                { value: 4096, label: qsTr("%1 pixels").arg(4096) },
                                                { value: 0, label: qsTr("Full size") }]
                    onChosen: value => root.longestSide = value
                }
                Hint {
                    objectName: "videoHint"
                    text: root.videos === 0 || root.longestSide === 0 ? ""
                          : root.onlyVideos ? qsTr("The light version is smaller and plays everywhere.")
                          : qsTr("Videos come in their light version.")
                }
                Hint {
                    objectName: "livePhotoHint"
                    text: root.livePhotos === 0 ? "" : qsTr("Of Live Photos only the still picture is copied.")
                }
            }
            Column {
                width: parent.width
                spacing: 6

                AppSwitch {
                    id: keepsPlace
                    objectName: "keepPlace"
                    text: qsTr("Keep the place")
                }
                Hint {
                    text: qsTr("Whoever gets the copy then sees where you were, and the time zone.")
                }
            }
            Column {
                width: parent.width
                spacing: 6
                visible: !root.onlyVideos

                AppSwitch {
                    id: writes
                    objectName: "writes"
                    text: qsTr("Text on photos")
                    onToggled: if (checked) words.forceActiveFocus()
                }
                AppTextField {
                    id: words
                    objectName: "text"
                    width: parent.width
                    visible: writes.checked
                    // As long as the server takes.
                    maximumLength: 80
                    placeholderText: qsTr("Text")
                    Accessible.name: qsTr("Text on photos")
                    onAccepted: if (root.acceptable) root.applied()
                }
                Hint {
                    text: root.videos === 0 ? qsTr("Small in the lower right corner, such as your name.")
                                            : qsTr("Small in the lower right corner, such as your name. Videos get no text.")
                }
            }
            Hint {
                text: root.single ? qsTr("The name of the file stays, even if it tells a place or a name.")
                                  : qsTr("The names of the files stay, even if they tell a place or a name.")
            }
            Paragraph {
                objectName: "problem"
                text: root.problem
                color: Theme.danger
                Accessible.role: Accessible.AlertMessage
            }
        }
    }
}
