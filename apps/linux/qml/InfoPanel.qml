pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// Everything known about the photo in the viewer: when and where it was taken, with what, the
// file, and who is in it.
Frost {
    id: root

    required property Assets assets
    property int index: -1
    required property PersonActions actions
    // Those nobody knows wait behind a button: a photo of a crowd has more than anybody wants to name.
    property bool allFaces: false
    readonly property var faces: {
        const unknown = info.faces.findIndex(face => face.name === "" && face.suggested === "")
        return root.allFaces || unknown < 0 ? info.faces : info.faces.slice(0, unknown + 3)
    }
    readonly property bool hasPhoto: index >= 0 && index < assets.count
    // A reload is when these change, so reading the count ties them to it.
    readonly property string date: assets.count > 0 ? assets.longDateText(index) : ""
    readonly property string time: assets.count > 0 ? assets.timeText(index) : ""
    readonly property string storedPlace: assets.count > 0 ? assets.place(index) : ""
    // The height that shows everything without scrolling.
    readonly property real contentHeight: content.implicitHeight + 2 * scroll.anchors.margins

    // Whether the time and the location can be corrected.
    property bool canCorrect: false

    // Opens a part of the library as a timeline.
    signal opened(int scope, string id, string title)
    signal timeRequested()
    signal locationRequested()

    radius: 22

    function askFace(face: var) {
        root.actions.askFace(face, Library.whereabouts([info.key]).shared)
    }

    function rejectFace(face: var, person: string, name: string) {
        root.actions.rejectFaces({ id: person }, [face.id], name !== "" ? qsTr("This is not %1").arg(name)
                                                                       : qsTr("Face removed from this person"))
    }

    AssetInfo {
        id: info
        library: Library
        key: root.visible && root.hasPhoto ? root.assets.assetKey(root.index) : -1
    }

    AppMenu {
        id: faceMenu
        property var face: null
        readonly property bool named: (face?.name ?? "") !== ""
        readonly property bool known: (face?.person ?? "") !== ""

        AppMenuItem {
            text: faceMenu.named ? qsTr("Somebody else…") : qsTr("Add name…")
            onTriggered: root.askFace(faceMenu.face)
        }
        AppMenuItem {
            visible: faceMenu.known
            text: faceMenu.named ? qsTr("Not %1").arg(faceMenu.face.name) : qsTr("Not this person")
            onTriggered: root.rejectFace(faceMenu.face, faceMenu.face.person, faceMenu.face.name)
        }
        AppMenuItem {
            visible: faceMenu.known
            text: qsTr("Use as cover photo")
            onTriggered: root.actions.setCover(faceMenu.face.person, faceMenu.face.id)
        }
    }

    component Heading: Label {
        color: Theme.secondaryText
        font.pixelSize: 12
        font.weight: Font.DemiBold
        font.capitalization: Font.AllUppercase
        font.letterSpacing: 0.6
    }

    component Value: Label {
        visible: text !== ""
        Layout.fillWidth: true
        color: Theme.text
        wrapMode: Text.Wrap
        font.pixelSize: 14
    }

    component Group: Rectangle {
        default property alias content: column.data
        Layout.fillWidth: true
        implicitHeight: column.implicitHeight + 28
        radius: 14
        color: Qt.rgba(1, 1, 1, 0.06)

        ColumnLayout {
            id: column
            x: 14
            y: 14
            width: parent.width - 28
            spacing: 4
        }
    }

    SmoothScroll {
        // The Flickable inside the ScrollView.
        flickable: scroll.contentItem
    }

    ScrollView {
        id: scroll
        anchors.fill: parent
        anchors.margins: 6
        contentWidth: availableWidth
        clip: true

        ColumnLayout {
            id: content
            width: scroll.availableWidth
            spacing: 12

            ColumnLayout {
                Layout.fillWidth: true
                Layout.margins: 14
                Layout.bottomMargin: 0
                spacing: 2

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 4

                    Label {
                        Layout.fillWidth: true
                        text: root.date
                        color: Theme.text
                        wrapMode: Text.Wrap
                        font.pixelSize: 17
                        font.weight: Font.Bold
                    }
                    IconButton {
                        Layout.alignment: Qt.AlignTop
                        visible: root.canCorrect
                        implicitHeight: 32
                        iconName: "clock"
                        fill: Theme.control
                        tip: qsTr("Adjust date and time…")
                        onClicked: root.timeRequested()
                    }
                }
                Label {
                    Layout.fillWidth: true
                    text: root.time
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }
                Value {
                    text: info.correctedTime
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }
                Value {
                    Layout.topMargin: 8
                    visible: Library.readOnly && text !== ""
                    text: info.caption
                    font.italic: true
                }
                TextArea {
                    id: description
                    Layout.fillWidth: true
                    Layout.topMargin: 6
                    Layout.leftMargin: -8
                    Layout.rightMargin: -8
                    visible: !Library.readOnly && info.status === AssetInfo.Ready
                    leftPadding: 8
                    rightPadding: 8
                    topPadding: 6
                    bottomPadding: 6
                    placeholderText: qsTr("Add a description")
                    placeholderTextColor: Theme.tertiaryText
                    wrapMode: TextEdit.Wrap
                    color: Theme.text
                    selectionColor: Theme.accent
                    font.pixelSize: 14
                    font.italic: text !== ""
                    background: Rectangle {
                        radius: 8
                        color: description.activeFocus ? Qt.rgba(0, 0, 0, 0.25) : description.hovered ? Theme.control : "transparent"
                        border.width: description.activeFocus ? 1 : 0
                        border.color: Theme.accent
                    }

                    function save() {
                        if (info.key >= 0 && text !== info.caption)
                            Library.setDescription(info.key, text)
                    }

                    // Keys typed here are text, not the viewer's shortcuts.
                    Keys.onShortcutOverride: event => event.accepted = true
                    Keys.onEscapePressed: {
                        text = info.caption
                        focus = false
                    }
                    Keys.onReturnPressed: event => {
                        if (event.modifiers & Qt.ShiftModifier)
                            event.accepted = false
                        else
                            focus = false
                    }
                    onActiveFocusChanged: if (!activeFocus) save()

                    Connections {
                        target: info
                        function onChanged() {
                            if (!description.activeFocus)
                                description.text = info.caption
                        }
                    }
                }
            }

            BusyIndicator {
                Layout.alignment: Qt.AlignHCenter
                Layout.preferredWidth: 32
                Layout.preferredHeight: 32
                visible: running
                running: info.status === AssetInfo.Loading
            }

            Label {
                Layout.fillWidth: true
                Layout.leftMargin: 14
                Layout.rightMargin: 14
                visible: info.status === AssetInfo.Failed
                text: qsTr("Details are not available.") + " " + Library.describe(info.problem)
                color: Theme.secondaryText
                wrapMode: Text.Wrap
                font.pixelSize: 13
            }

            Group {
                visible: info.status === AssetInfo.Ready

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 8

                    Label {
                        Layout.fillWidth: true
                        text: info.camera !== "" ? info.camera : qsTr("Unknown camera")
                        color: Theme.text
                        elide: Text.ElideRight
                        font.pixelSize: 15
                        font.weight: Font.DemiBold
                    }
                    Label {
                        visible: info.format !== ""
                        text: info.format
                        color: Theme.secondaryText
                        font.pixelSize: 11
                        font.weight: Font.Bold
                        leftPadding: 6
                        rightPadding: 6
                        topPadding: 2
                        bottomPadding: 2
                        background: Rectangle {
                            radius: 4
                            color: Theme.control
                        }
                    }
                }
                Value {
                    text: info.lens
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }
                Value {
                    text: [info.megapixels, info.dimensions, info.fileSize].filter(part => part !== "").join("  ·  ")
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }

                Rectangle {
                    Layout.fillWidth: true
                    Layout.topMargin: 8
                    Layout.bottomMargin: 4
                    implicitHeight: 1
                    visible: exposure.visible
                    color: Theme.hairline
                }

                RowLayout {
                    id: exposure
                    Layout.fillWidth: true
                    visible: info.iso !== "" || info.focalLength !== "" || info.aperture !== "" || info.exposure !== ""
                    spacing: 0

                    Repeater {
                        model: [info.iso, info.focalLength, info.aperture, info.exposure]

                        Label {
                            required property string modelData
                            Layout.fillWidth: true
                            Layout.preferredWidth: 1
                            horizontalAlignment: Text.AlignHCenter
                            text: modelData !== "" ? modelData : "–"
                            color: modelData !== "" ? Theme.text : Theme.tertiaryText
                            font.pixelSize: 13
                            font.features: { "tnum": 1 }
                        }
                    }
                }
            }

            Group {
                visible: info.people.length > 0 || info.faces.length > 0

                Heading { text: qsTr("People") }

                Repeater {
                    model: root.faces

                    RowLayout {
                        id: row
                        required property var modelData
                        readonly property bool named: modelData.name !== ""
                        readonly property bool suggested: modelData.suggested !== ""

                        Layout.fillWidth: true
                        Layout.topMargin: 6
                        spacing: 4

                        Face {
                            Layout.preferredWidth: 36
                            Layout.preferredHeight: 36
                            Layout.rightMargin: 4
                            face: row.modelData.id
                        }
                        Item {
                            Layout.fillWidth: true
                            implicitHeight: name.implicitHeight
                            visible: !row.suggested

                            IconButton {
                                id: name
                                width: Math.min(implicitWidth, parent.width)
                                implicitHeight: 32
                                leftPadding: 8
                                rightPadding: 8
                                text: row.named ? row.modelData.name : qsTr("Add name…")
                                color: row.named ? Theme.text : Theme.secondaryText
                                onClicked: {
                                    if (row.named)
                                        root.opened(Assets.Person, row.modelData.person, row.modelData.name)
                                    else
                                        root.askFace(row.modelData)
                                }
                            }
                        }
                        Label {
                            Layout.fillWidth: true
                            visible: row.suggested
                            leftPadding: 8
                            text: qsTr("Is this %1?").arg(row.modelData.suggestedName)
                            wrapMode: Text.Wrap
                            color: Theme.text
                            font.pixelSize: 14
                        }
                        IconButton {
                            visible: row.suggested
                            implicitHeight: 32
                            iconName: "check"
                            fill: Theme.control
                            tip: qsTr("Yes, %1").arg(row.modelData.suggestedName)
                            onClicked: root.actions.assignFaces({ id: row.modelData.suggested }, [row.modelData.id],
                                                                qsTr("Given to %1").arg(row.modelData.suggestedName))
                        }
                        IconButton {
                            visible: row.suggested
                            implicitHeight: 32
                            iconName: "close"
                            fill: Theme.control
                            tip: qsTr("Not %1").arg(row.modelData.suggestedName)
                            onClicked: root.rejectFace(row.modelData, row.modelData.suggested, row.modelData.suggestedName)
                        }
                        IconButton {
                            id: more
                            visible: row.modelData.person !== "" || row.suggested
                            implicitHeight: 32
                            iconName: "more"
                            tip: row.named ? qsTr("Actions for %1").arg(row.modelData.name) : qsTr("Actions for this face")
                            ToolTip.visible: hovered && !faceMenu.visible
                            onClicked: {
                                faceMenu.face = row.modelData
                                faceMenu.popup(more, more.width - faceMenu.width, more.height + 4)
                            }
                        }
                    }
                }
                Button {
                    visible: root.faces.length < info.faces.length
                    flat: true
                    text: qsTr("%Ln more face(s)", "", info.faces.length - root.faces.length)
                    onClicked: root.allFaces = true
                }

                Flow {
                    visible: info.people.length > 0
                    Layout.fillWidth: true
                    Layout.topMargin: 6
                    spacing: 6

                    Repeater {
                        model: info.people

                        ToolButton {
                            id: person
                            required property var modelData
                            text: person.modelData.name
                            hoverEnabled: true
                            leftPadding: 4
                            rightPadding: 12
                            topPadding: 4
                            bottomPadding: 4
                            onClicked: root.opened(Assets.Person, person.modelData.id, person.modelData.name)

                            contentItem: Row {
                                spacing: 8

                                Face {
                                    width: 28
                                    height: 28
                                    anchors.verticalCenter: parent.verticalCenter
                                    // Immich has a face of the person instead of each in the photo.
                                    face: person.modelData.id
                                }
                                Label {
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: person.text
                                    color: Theme.text
                                    font.pixelSize: 13
                                    font.weight: Font.Medium
                                }
                            }

                            background: Rectangle {
                                radius: height / 2
                                color: person.hovered ? Theme.controlHover : Theme.control
                            }
                        }
                    }
                }
            }

            Group {
                id: whereabouts
                readonly property string place: info.location !== "" ? info.location : root.storedPlace
                visible: whereabouts.place !== "" || root.canCorrect

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 4

                    Heading {
                        Layout.fillWidth: true
                        text: qsTr("Place")
                    }
                    IconButton {
                        visible: root.canCorrect
                        implicitHeight: 32
                        iconName: "pin"
                        fill: Theme.control
                        tip: qsTr("Adjust location…")
                        onClicked: root.locationRequested()
                    }
                }

                Value {
                    text: whereabouts.place
                }
                Value {
                    visible: info.status === AssetInfo.Ready && info.coordinates === "" && whereabouts.place === ""
                    text: qsTr("No location")
                    color: Theme.secondaryText
                }
                Value {
                    text: info.coordinates
                    color: Theme.secondaryText
                    font.pixelSize: 13
                    font.features: { "tnum": 1 }
                }
                Value {
                    text: info.correctedLocation
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }
                Button {
                    Layout.topMargin: 6
                    visible: info.mapUrl.toString() !== ""
                    flat: true
                    text: qsTr("Show on Map")
                    onClicked: Qt.openUrlExternally(info.mapUrl)
                }
            }

            Group {
                visible: info.libraryName !== ""

                Heading { text: qsTr("Library") }

                Value {
                    Layout.topMargin: 4
                    text: info.libraryName
                }
                Value {
                    text: info.contributor
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }
            }

            Group {
                visible: info.status === AssetInfo.Ready && info.fileName !== ""

                Heading { text: qsTr("File") }

                Value {
                    Layout.topMargin: 4
                    text: info.fileName
                    wrapMode: Text.WrapAnywhere
                }
            }

            Item { implicitHeight: 8 }
        }
    }
}
