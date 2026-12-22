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
    readonly property bool hasPhoto: index >= 0 && index < assets.count
    readonly property string storedPlace: hasPhoto ? assets.place(index) : ""
    // The height that shows everything without scrolling.
    readonly property real contentHeight: content.implicitHeight + 2 * scroll.anchors.margins

    // Opens a part of the library as a timeline.
    signal opened(int scope, string id, string title)

    radius: 22

    AssetInfo {
        id: info
        library: Library
        key: root.visible && root.hasPhoto ? root.assets.assetKey(root.index) : -1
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

                Label {
                    Layout.fillWidth: true
                    text: root.hasPhoto ? root.assets.longDateText(root.index) : ""
                    color: Theme.text
                    wrapMode: Text.Wrap
                    font.pixelSize: 17
                    font.weight: Font.Bold
                }
                Label {
                    Layout.fillWidth: true
                    text: root.hasPhoto ? root.assets.timeText(root.index) : ""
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
                visible: info.status === AssetInfo.Ready && info.people.length > 0

                Heading { text: qsTr("People") }

                Flow {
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
                                    personId: person.modelData.id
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
                visible: location.text !== ""

                Heading { text: qsTr("Place") }

                Value {
                    id: location
                    Layout.topMargin: 4
                    text: info.location !== "" ? info.location : root.storedPlace
                }
                Value {
                    text: info.coordinates
                    color: Theme.secondaryText
                    font.pixelSize: 13
                    font.features: { "tnum": 1 }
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
