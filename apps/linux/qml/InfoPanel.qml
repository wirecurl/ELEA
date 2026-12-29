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
    // Of the same photo.
    required property AssetInfo info
    required property PersonActions actions
    // Those nobody knows wait behind a button: a photo of a crowd has more than anybody wants to name.
    property bool allFaces: false
    readonly property var faces: {
        // Their pictures come from the server, so none are asked for behind a closed panel.
        if (!root.visible)
            return []
        const unknown = root.info.faces.filter(face => face.name === "" && face.suggested === "")
        return root.allFaces ? root.info.faces : root.info.faces.filter(face => !unknown.slice(3).includes(face))
    }
    // The face whose row the pointer or the focus is in; empty for none.
    property string markedFace
    readonly property bool hasPhoto: index >= 0 && index < assets.count
    // A reload is when these change, so reading the count ties them to it.
    readonly property string date: info.undated ? qsTr("No capture time") : assets.count > 0 ? assets.longDateText(index) : ""
    readonly property string time: assets.count > 0 && !info.undated ? assets.timeText(index) : ""
    readonly property string storedPlace: assets.count > 0 ? assets.place(index) : ""
    // The height that shows everything without scrolling.
    readonly property real contentHeight: content.implicitHeight + 2 * scroll.anchors.margins

    // Whether the time and the location can be corrected.
    property bool canCorrect: false
    // Whether the same goes for what it was recognised as.
    property bool canRecognise: false
    // And for its stars and keywords.
    property bool canLabel: false
    // Off in the trash, where the faces can only be looked at.
    property bool canChange: true
    property bool faceMenuShown: false

    // Opens a part of the library as a timeline.
    signal opened(int scope, string id, string title)
    signal timeRequested()
    signal locationRequested()
    signal contentsRequested()
    signal labelsRequested()
    signal historyRequested()
    signal resetRequested()
    signal untrimRequested()
    signal faceMenuRequested(var face, Item button)

    radius: 22

    PhotoQuery { id: withKeyword }

    function askFace(face: var) {
        root.actions.askFace(face, Library.whereabouts([root.info.key]).shared)
    }

    component Heading: AppLabel {
        color: Theme.secondaryText
        font.pixelSize: 12
        font.weight: Font.DemiBold
        font.capitalization: Font.AllUppercase
        font.letterSpacing: 0.6
    }

    component Value: AppLabel {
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

                    AppLabel {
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
                        tip: qsTr("Adjust date and time…")
                        onClicked: root.timeRequested()
                    }
                }
                Value {
                    text: root.time
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }
                Value {
                    text: root.info.addedToAlbum
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }
                Value {
                    text: root.info.correctedTime
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }
                Value {
                    Layout.topMargin: 8
                    visible: Library.readOnly && text !== ""
                    text: root.info.caption
                    font.italic: true
                }
                TextArea {
                    id: description
                    Layout.fillWidth: true
                    Layout.topMargin: 6
                    Layout.leftMargin: -8
                    Layout.rightMargin: -8
                    visible: !Library.readOnly && root.info.status === AssetInfo.Ready
                    leftPadding: 8
                    rightPadding: 8
                    topPadding: 6
                    bottomPadding: 6
                    placeholderText: qsTr("Add a description")
                    placeholderTextColor: Theme.tertiaryText
                    wrapMode: TextEdit.Wrap
                    color: Theme.text
                    selectionColor: Theme.accent
                    selectedTextColor: Theme.text
                    ContextMenu.menu: TextMenu { editor: description }
                    font.pixelSize: 14
                    font.italic: text !== ""
                    background: Rectangle {
                        radius: 8
                        color: description.activeFocus ? Qt.rgba(0, 0, 0, 0.25) : description.hovered ? Theme.control : "transparent"
                        border.width: description.activeFocus ? 1 : 0
                        border.color: Theme.accent
                    }

                    function save() {
                        if (root.info.key >= 0 && text !== root.info.caption)
                            Library.setDescription(root.info.key, text)
                    }

                    // Keys typed here are text, not the viewer's shortcuts.
                    Keys.onShortcutOverride: event => event.accepted = true
                    Keys.onEscapePressed: {
                        text = root.info.caption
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
                        target: root.info
                        function onChanged() {
                            if (!description.activeFocus)
                                description.text = root.info.caption
                        }
                    }
                }
            }

            AppBusyIndicator {
                Layout.alignment: Qt.AlignHCenter
                Layout.preferredWidth: 32
                Layout.preferredHeight: 32
                visible: running
                running: root.info.status === AssetInfo.Loading
            }

            AppLabel {
                Layout.fillWidth: true
                Layout.leftMargin: 14
                Layout.rightMargin: 14
                visible: root.info.status === AssetInfo.Failed
                text: qsTr("Details are not available.") + " " + Library.describe(root.info.problem)
                color: Theme.secondaryText
                wrapMode: Text.Wrap
                font.pixelSize: 13
            }

            Group {
                visible: root.info.albumOnly

                Value {
                    text: [root.info.megapixels, root.info.dimensions, root.assets.count > 0 ? root.assets.durationText(root.index) : ""]
                          .filter(part => part !== "").join("  ·  ")
                }
                Value {
                    text: qsTr("You see this through the album alone. Where and with what it was taken stays with whoever added it.")
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }
            }

            Group {
                visible: root.info.status === AssetInfo.Ready

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 8

                    AppLabel {
                        Layout.fillWidth: true
                        text: root.info.camera !== "" ? root.info.camera : qsTr("Unknown camera")
                        color: Theme.text
                        elide: Text.ElideRight
                        font.pixelSize: 15
                        font.weight: Font.DemiBold
                    }
                    AppLabel {
                        visible: root.info.format !== ""
                        text: root.info.format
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
                    text: root.info.lens
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }
                Value {
                    text: [root.info.megapixels, root.info.dimensions, root.info.fileSize].filter(part => part !== "").join("  ·  ")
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
                    visible: root.info.iso !== "" || root.info.focalLength !== "" || root.info.aperture !== "" || root.info.exposure !== ""
                    spacing: 0

                    Repeater {
                        model: [root.info.iso, root.info.focalLength, root.info.aperture, root.info.exposure]

                        AppLabel {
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
                visible: root.info.people.length > 0 || root.info.faces.length > 0

                Heading { text: qsTr("People") }

                Repeater {
                    model: root.faces

                    RowLayout {
                        id: row
                        required property var modelData
                        readonly property bool named: modelData.name !== ""
                        readonly property bool suggested: modelData.suggested !== ""
                        readonly property bool pointed: rowHover.hovered || name.activeFocus || yes.activeFocus
                                                        || no.activeFocus || more.activeFocus

                        function mark() {
                            if (row.pointed)
                                root.markedFace = row.modelData.id
                            else if (root.markedFace === row.modelData.id)
                                root.markedFace = ""
                        }

                        onPointedChanged: row.mark()
                        Component.onDestruction: if (root.markedFace === row.modelData.id) root.markedFace = ""

                        Layout.fillWidth: true
                        Layout.topMargin: 6
                        spacing: 4

                        HoverHandler { id: rowHover }
                        Face {
                            Layout.preferredWidth: 36
                            Layout.preferredHeight: 36
                            Layout.rightMargin: 4
                            face: row.modelData.id
                        }
                        Item {
                            Layout.fillWidth: true
                            implicitHeight: name.implicitHeight + (away.visible ? away.implicitHeight : 0)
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
                            AppLabel {
                                id: away
                                anchors.top: name.bottom
                                visible: row.modelData.cutAway
                                leftPadding: 8
                                text: qsTr("Not in the crop")
                                color: Theme.secondaryText
                                font.pixelSize: 13
                            }
                        }
                        AppLabel {
                            Layout.fillWidth: true
                            visible: row.suggested
                            leftPadding: 8
                            text: qsTr("Is this %1?").arg(row.modelData.suggestedName)
                            wrapMode: Text.Wrap
                            color: Theme.text
                            font.pixelSize: 14
                        }
                        IconButton {
                            id: yes
                            visible: row.suggested
                            implicitHeight: 32
                            iconName: "check"
                            tip: qsTr("Yes, %1").arg(row.modelData.suggestedName)
                            onClicked: root.actions.confirmFace(row.modelData)
                        }
                        IconButton {
                            id: no
                            visible: row.suggested
                            implicitHeight: 32
                            iconName: "close"
                            tip: qsTr("Not %1").arg(row.modelData.suggestedName)
                            onClicked: root.actions.rejectFace(row.modelData, row.modelData.suggested, row.modelData.suggestedName)
                        }
                        IconButton {
                            id: more
                            visible: root.canChange || row.modelData.person !== ""
                            implicitHeight: 32
                            iconName: "more"
                            tip: row.named ? qsTr("Actions for %1").arg(row.modelData.name) : qsTr("Actions for this face")
                            ToolTip.visible: hovered && !root.faceMenuShown
                            onClicked: root.faceMenuRequested(row.modelData, more)
                        }
                    }
                }
                LeadingText {
                    Layout.leftMargin: -leftPadding
                    visible: root.faces.length < root.info.faces.length
                    pointing: 90
                    text: qsTr("%Ln more face(s)", "", root.info.faces.length - root.faces.length)
                    onClicked: root.allFaces = true
                }

                Flow {
                    visible: root.info.people.length > 0
                    Layout.fillWidth: true
                    Layout.topMargin: 6
                    spacing: 6

                    Repeater {
                        model: root.info.people

                        ToolButton {
                            id: person
                            required property var modelData
                            text: person.modelData.name
                            Accessible.name: text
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
                                AppLabel {
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: person.text
                                    color: Theme.text
                                    font.pixelSize: 13
                                    font.weight: Font.Medium
                                }
                            }

                            background: Rectangle {
                                radius: height / 2
                                color: person.down ? Theme.controlPressed : person.hovered ? Theme.controlHover : Theme.control
                                border.width: person.visualFocus ? 2 : 0
                                border.color: Theme.accent
                            }
                        }
                    }
                }
            }

            Group {
                id: whereabouts
                readonly property string place: root.info.location !== "" ? root.info.location : root.storedPlace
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
                        tip: qsTr("Adjust location…")
                        onClicked: root.locationRequested()
                    }
                }

                Value {
                    text: whereabouts.place
                }
                Value {
                    visible: root.info.status === AssetInfo.Ready && root.info.coordinates === "" && whereabouts.place === ""
                    text: qsTr("No location")
                    color: Theme.secondaryText
                }
                Value {
                    text: root.info.coordinates
                    color: Theme.secondaryText
                    font.pixelSize: 13
                    font.features: { "tnum": 1 }
                }
                Value {
                    text: root.info.correctedLocation
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }
                LeadingText {
                    Layout.leftMargin: -leftPadding
                    visible: root.info.mapUrl.toString() !== ""
                    text: qsTr("Show on Map")
                    onClicked: Qt.openUrlExternally(root.info.mapUrl)
                }
            }

            Group {
                id: labels
                objectName: "labelsGroup"
                readonly property int stars: root.info.labels?.stars ?? 0
                readonly property list<string> keywords: root.info.labels?.keywords ?? []
                // Only its heading as long as there is nothing to say.
                visible: root.info.labels !== undefined
                         && (root.canLabel || labels.stars > 0 || labels.keywords.length > 0)

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 4

                    Heading {
                        Layout.fillWidth: true
                        text: qsTr("Stars and keywords")
                    }
                    IconButton {
                        objectName: "editLabels"
                        visible: root.canLabel
                        implicitHeight: 32
                        iconName: "pencil"
                        tip: qsTr("Change stars and keywords")
                        onClicked: root.labelsRequested()
                    }
                }

                Stars {
                    visible: labels.stars > 0
                    stars: labels.stars
                }
                // Each leads to the photos with it.
                Flow {
                    Layout.fillWidth: true
                    visible: labels.keywords.length > 0
                    spacing: 6

                    Repeater {
                        model: labels.keywords

                        IconButton {
                            id: keyword
                            required property string modelData
                            objectName: "keyword"
                            implicitHeight: 32
                            width: Math.min(implicitWidth, parent?.width ?? 0)
                            text: keyword.modelData
                            fill: Theme.control
                            font.pixelSize: 13
                            onClicked: {
                                withKeyword.keywords = [keyword.modelData]
                                root.opened(Assets.Search, withKeyword.id, withKeyword.title)
                            }
                        }
                    }
                }
            }

            Group {
                objectName: "contentsGroup"
                visible: root.info.contents !== undefined

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 4

                    Heading {
                        Layout.fillWidth: true
                        text: qsTr("Recognised as")
                    }
                    IconButton {
                        objectName: "correctContents"
                        visible: root.canRecognise
                        implicitHeight: 32
                        iconName: "pencil"
                        tip: qsTr("Recognised as…")
                        onClicked: root.contentsRequested()
                    }
                }

                Value {
                    readonly property list<int> contents: root.info.contents ?? []
                    text: contents.length > 0 ? contents.map(content => Library.contentName(content)).join(", ")
                                              : qsTr("Nothing so far")
                    color: contents.length > 0 ? Theme.text : Theme.secondaryText
                }
            }

            Group {
                objectName: "editGroup"
                visible: root.info.edit !== AssetInfo.NoEdit

                Heading { text: qsTr("Edited") }

                Value {
                    Layout.topMargin: 4
                    text: root.info.edit === AssetInfo.NotDrawn
                          ? qsTr("The server could not draw the edit, so the photo shows as before. Save the edit again to retry.")
                          : root.info.editShown ? qsTr("The photo shows as edited. The original stays as it is.")
                                                : qsTr("The server is still drawing the edit; the photo shows as before until then.")
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }
                Value {
                    visible: root.info.editedLater
                    text: Library.describe(Library.Problem.LaterEdit)
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }
                LeadingText {
                    objectName: "editHistory"
                    Layout.leftMargin: -leftPadding
                    visible: root.canChange && !Library.readOnly && !root.info.editedLater
                    text: qsTr("History")
                    onClicked: root.historyRequested()
                }
                IconButton {
                    objectName: "resetEdit"
                    Layout.topMargin: 6
                    visible: root.canChange && !Library.readOnly
                    implicitHeight: 32
                    font.pixelSize: 13
                    fill: Theme.control
                    text: qsTr("Back to the original")
                    onClicked: root.resetRequested()
                }
            }

            Group {
                objectName: "trimGroup"
                visible: root.info.trim !== ""

                Heading { text: qsTr("Trimmed") }

                Value {
                    Layout.topMargin: 4
                    text: root.info.trim
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }
                Value {
                    objectName: "trimNote"
                    visible: text !== ""
                    text: root.info.trimNote
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }
                LeadingText {
                    objectName: "trimHistory"
                    Layout.leftMargin: -leftPadding
                    visible: root.canChange && !Library.readOnly
                    text: qsTr("History")
                    onClicked: root.historyRequested()
                }
                IconButton {
                    objectName: "untrim"
                    Layout.topMargin: 6
                    visible: root.canChange && !Library.readOnly
                    implicitHeight: 32
                    font.pixelSize: 13
                    fill: Theme.control
                    text: qsTr("Show the whole video")
                    onClicked: root.untrimRequested()
                }
            }

            Group {
                visible: root.info.libraryName !== ""

                Heading { text: qsTr("Library") }

                Value {
                    Layout.topMargin: 4
                    text: root.info.libraryName
                }
                Value {
                    text: root.info.contributor
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }
            }

            Group {
                visible: root.info.status === AssetInfo.Ready && root.info.fileName !== ""

                Heading { text: qsTr("File") }

                Value {
                    Layout.topMargin: 4
                    text: root.info.fileName
                    wrapMode: Text.WrapAnywhere
                }
            }

            Item { implicitHeight: 8 }
        }
    }
}
