pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// The bell: how many notices the user has not seen, and the notices themselves. They tell what needs attention, such as
// a phone that stopped backing up, which albums others share with the user, and what they put in the trash of what the
// user added to the shared library. What guests sent waits on a page of its own.
IconButton {
    id: root

    // As Library.notices holds them.
    property var notices: []
    property int unseen: 0
    // A notice is being marked seen; marking waits until it is done.
    property bool saving: false
    property bool canChange: true
    // What the frosted panel shows through, as Frost takes it: the scene, its blurred capture and the tint.
    required property Item backdrop
    required property Item blur
    required property color tint

    signal markSeen(string id)
    signal retireDevice(string id, string name)
    // Untyped: QML has no type for the 64-bit keys.
    signal restore(var keys)
    signal showInTrash(string id)
    signal showAlbum(string id, string name)
    signal showGuests()

    height: 44
    iconName: "bell"
    tip: unseen > 0 ? qsTr("Notifications, %Ln new", "", unseen) : qsTr("Notifications")
    ToolTip.visible: hovered && !popup.visible
    onClicked: popup.open()

    // The bell sits at the right edge, so a wider window moves the open panel.
    Connections {
        target: root.Window.window
        enabled: popup.opened
        function onWidthChanged() { glass.updateOrigin() }
    }

    CountBadge {
        objectName: "badge"
        x: root.width - width + 2
        y: -2
        count: root.unseen
    }

    Popup {
        id: popup
        objectName: "noticesPopup"
        y: root.height + 10
        x: root.width - width
        width: 400
        padding: 6
        topPadding: 14
        focus: true
        transformOrigin: Item.TopRight

        enter: Transition {
            NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Theme.fast }
            NumberAnimation { property: "scale"; from: 0.96; to: 1; duration: Theme.fast; easing.type: Easing.OutCubic }
        }
        exit: Transition {
            NumberAnimation { property: "opacity"; from: 1; to: 0; duration: 120 }
        }

        // Placed only once the popup is, so the frost shows what lies beneath it.
        onOpened: glass.updateOrigin()
        background: Frost {
            id: glass
            source: root.blur
            backdrop: root.backdrop
            radius: 14
            tint: root.tint
        }

        contentItem: Column {
            spacing: 6

            AppLabel {
                leftPadding: 10
                text: qsTr("Notifications")
                color: Theme.text
                font.pixelSize: 15
                font.weight: Font.Bold
            }

            Column {
                width: parent.width
                visible: root.notices.length === 0
                topPadding: 18
                bottomPadding: 22
                leftPadding: 16
                rightPadding: 16
                spacing: 4

                AppLabel {
                    width: parent.width - 32
                    horizontalAlignment: Text.AlignHCenter
                    text: qsTr("No notifications")
                    color: Theme.text
                    font.pixelSize: 14
                    font.weight: Font.DemiBold
                }
                AppLabel {
                    width: parent.width - 32
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.Wrap
                    text: qsTr("You’ll hear here when a phone stops backing up, someone shares an album with you, a guest sends photos, or a photo you shared goes to the trash.")
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }
            }

            ListView {
                id: list
                width: parent.width
                height: Math.min(contentHeight, Math.max(160, root.Window.height - 180))
                visible: list.count > 0
                clip: true
                spacing: 2
                boundsBehavior: Flickable.StopAtBounds
                model: root.notices
                ScrollBar.vertical: ScrollBar {}

                delegate: FocusScope {
                    id: entry

                    required property var modelData
                    required property int index
                    readonly property bool attention: !modelData.seen
                    // It says what it is about; otherwise it is about photos in the trash.
                    readonly property bool worded: modelData.title !== undefined
                    readonly property var previews: modelData.previews ?? []
                    readonly property int inTrash: modelData.keys?.length ?? 0
                    readonly property int more: inTrash - previews.length

                    width: ListView.view.width
                    height: body.implicitHeight + 20
                    // Tabbing through the buttons scrolls the notice they belong to into view.
                    onActiveFocusChanged: if (activeFocus) ListView.view.positionViewAtIndex(index, ListView.Contain)

                    Rectangle {
                        anchors.fill: parent
                        radius: 10
                        color: entry.attention ? Theme.control : "transparent"
                    }

                    Rectangle {
                        x: 12
                        y: 16
                        width: 8
                        height: 8
                        radius: 4
                        visible: entry.attention
                        color: Theme.accent
                    }

                    Column {
                        id: body
                        x: 30
                        y: 10
                        width: entry.width - x - 12
                        spacing: 6

                        AppLabel {
                            width: parent.width - (seen.visible ? seen.width : 0)
                            wrapMode: Text.Wrap
                            text: entry.worded ? entry.modelData.title
                                  : entry.modelData.people > 1
                                  ? qsTr("%1 put %Ln of your photo(s) in the trash", "several people", entry.modelData.count).arg(entry.modelData.names)
                                  : qsTr("%1 put %Ln of your photo(s) in the trash", "", entry.modelData.count).arg(entry.modelData.names)
                            color: Theme.text
                            font.pixelSize: 14
                            font.weight: entry.attention ? Font.DemiBold : Font.Medium
                            Accessible.description: entry.attention ? qsTr("New") : ""
                        }

                        AppLabel {
                            width: parent.width
                            wrapMode: Text.Wrap
                            text: {
                                const parts = [entry.modelData.updatedAt.toLocaleString(Qt.locale(), Locale.ShortFormat)]
                                if (entry.modelData.deleted > 0) {
                                    if (entry.inTrash > 0)
                                        parts.push(qsTr("%Ln still in the trash", "", entry.inTrash))
                                    parts.push(qsTr("%Ln deleted permanently", "", entry.modelData.deleted))
                                }
                                return parts.join("  ·  ")
                            }
                            color: Theme.secondaryText
                            font.pixelSize: 12
                        }

                        AppLabel {
                            width: parent.width
                            visible: text !== ""
                            wrapMode: Text.Wrap
                            text: [entry.modelData.text, entry.modelData.page].filter(part => part).join(" ")
                            color: Theme.secondaryText
                            font.pixelSize: 13
                        }

                        AbstractButton {
                            id: pictures
                            visible: entry.inTrash > 0
                            hoverEnabled: true
                            focusPolicy: Qt.TabFocus
                            text: qsTr("Show in Trash")
                            Accessible.name: text
                            ToolTip.text: text
                            ToolTip.visible: hovered
                            ToolTip.delay: 700
                            onClicked: {
                                popup.close()
                                root.showInTrash(entry.modelData.id)
                            }

                            contentItem: Row {
                                spacing: 6

                                Repeater {
                                    model: entry.previews

                                    RoundedImage {
                                        required property var modelData
                                        width: 44
                                        height: 44
                                        radius: 8
                                        source: Library.imageSource(modelData, "regular")
                                        sourceSize: Qt.size(88, 88)
                                    }
                                }
                                Rectangle {
                                    visible: entry.more > 0
                                    width: 44
                                    height: 44
                                    radius: 8
                                    color: Theme.control
                                    Accessible.name: qsTr("%Ln more", "", entry.more)

                                    AppLabel {
                                        anchors.centerIn: parent
                                        text: qsTr("+%L1").arg(entry.more)
                                        color: Theme.secondaryText
                                        font.pixelSize: 12
                                        font.weight: Font.DemiBold
                                    }
                                }
                                Image {
                                    anchors.verticalCenter: parent.verticalCenter
                                    source: Theme.icon("next")
                                    sourceSize: Qt.size(16, 16)
                                    opacity: Theme.secondaryText.a
                                }
                            }
                            background: Rectangle {
                                anchors.fill: parent
                                anchors.margins: -4
                                radius: 12
                                color: pictures.down ? Theme.controlPressed : pictures.hovered ? Theme.controlHover : "transparent"
                                border.width: pictures.visualFocus ? 2 : 0
                                border.color: Theme.accent
                            }
                        }

                        Flow {
                            width: parent.width
                            spacing: 6

                            IconButton {
                                height: 32
                                visible: entry.inTrash > 0
                                enabled: root.canChange
                                text: qsTr("Restore")
                                fill: Theme.control
                                font.pixelSize: 13
                                onClicked: root.restore(entry.modelData.keys)
                            }
                            IconButton {
                                height: 32
                                visible: entry.modelData.album !== undefined
                                text: qsTr("Open Album")
                                fill: Theme.control
                                font.pixelSize: 13
                                onClicked: {
                                    popup.close()
                                    root.showAlbum(entry.modelData.album, entry.modelData.name)
                                }
                            }
                            IconButton {
                                objectName: "lookThroughButton"
                                height: 32
                                visible: entry.modelData.ofGuests === true
                                text: qsTr("Look through")
                                fill: Theme.control
                                font.pixelSize: 13
                                onClicked: {
                                    popup.close()
                                    root.showGuests()
                                }
                            }
                            IconButton {
                                height: 32
                                visible: (entry.modelData.deviceId ?? "") !== ""
                                enabled: !root.saving
                                text: qsTr("No Longer Used")
                                fill: Theme.control
                                font.pixelSize: 13
                                onClicked: {
                                    // The answer shows beneath the panel.
                                    popup.close()
                                    root.retireDevice(entry.modelData.deviceId, entry.modelData.device)
                                }
                            }
                        }
                    }
                    IconButton {
                        id: seen
                        anchors.right: parent.right
                        anchors.rightMargin: 4
                        y: 3
                        height: 32
                        visible: entry.attention
                        enabled: !root.saving
                        iconName: "check"
                        tip: qsTr("Mark as Seen")
                        onClicked: root.markSeen(entry.modelData.id)
                    }
                }
            }
        }
    }
}
