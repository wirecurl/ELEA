pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// Whom an album is shared with: its owner decides, everybody in it sees. What changes here holds at once.
AppDialog {
    id: root

    required property AlbumMembers members
    // As in Library.albums.
    property var album: null
    // Why the last change was not made; empty for none.
    property string failure
    readonly property bool own: root.album?.own === true
    readonly property bool smart: root.album?.smart === true
    readonly property bool ready: root.members.status === AlbumMembers.Status.Ready
    readonly property bool empty: root.ready && root.members.members.length === 0

    // Whether somebody may add to the album, as options.
    readonly property var roles: [
        { value: false, label: qsTr("Can look") },
        { value: true, label: qsTr("Can look and add") }
    ]

    signal shareRequested()
    // member as in AlbumMembers.members
    signal unshareRequested(var member)

    component PersonRow: Item {
        id: person
        required property string name
        property string detail
        default property alias controls: trailing.data

        width: parent ? parent.width : 0
        height: Math.max(56, texts.implicitHeight + 16)

        Initials {
            id: disc
            anchors.verticalCenter: parent.verticalCenter
            width: 36
            height: 36
            name: person.name
            color: Theme.accent
        }
        Column {
            id: texts
            anchors.left: disc.right
            anchors.leftMargin: 14
            anchors.right: trailing.left
            anchors.rightMargin: 14
            anchors.verticalCenter: parent.verticalCenter
            spacing: 2

            Label {
                width: parent.width
                text: person.name
                wrapMode: Text.Wrap
                maximumLineCount: 2
                elide: Text.ElideRight
                color: Theme.text
                font.pixelSize: 15
                font.weight: Font.Medium
            }
            Label {
                width: parent.width
                visible: text !== ""
                text: person.detail
                wrapMode: Text.Wrap
                color: Theme.secondaryText
                font.pixelSize: 13
            }
        }
        Row {
            id: trailing
            anchors.right: parent.right
            // With the icon, not its ground, nearly in line with the text.
            anchors.rightMargin: -scroll.slack
            anchors.verticalCenter: parent.verticalCenter
            spacing: 4
        }
    }

    function about(isUser: bool, parts: var): string {
        return (isUser ? [qsTr("You")] : []).concat(parts.filter(part => part !== "")).join("  ·  ")
    }

    title: (root.own ? qsTr("Share “%1”") : qsTr("Who is in “%1”")).arg(root.album?.name ?? "")
    acceptText: qsTr("Done")
    cancellable: false
    leads: !firstShare.visible
    onAboutToShow: failure = ""

    tools: IconButton {
        visible: root.ready && root.members.shareable && !root.empty
        enabled: !root.members.busy
        iconName: "person-add"
        tip: qsTr("Share with somebody…")
        onClicked: root.shareRequested()
    }

    contentItem: DialogScroll {
        id: scroll
        implicitWidth: 540
        room: root.parent.height

        Column {
            x: scroll.slack
            width: scroll.width
            spacing: 16

            Paragraph {
                visible: root.own
                text: qsTr("People you add see what is in this album and when it was taken, as the album changes. They don’t see where, who is in the photos, or anything else from your library.")
            }
            SmartSharingNote {
                width: parent.width
                visible: root.own && root.smart
                blocked: root.ready && !root.members.shareable
            }
            AppBusyIndicator {
                anchors.horizontalCenter: parent.horizontalCenter
                running: !root.ready && root.members.status !== AlbumMembers.Status.Failed
                visible: running
            }
            Paragraph {
                visible: root.members.status === AlbumMembers.Status.Failed
                text: Library.describeLive(root.members.problem)
                color: Theme.text
            }
            IconButton {
                visible: root.members.status === AlbumMembers.Status.Failed
                text: qsTr("Try Again")
                fill: Theme.control
                onClicked: {
                    root.failure = ""
                    root.members.load()
                }
            }
            Column {
                width: parent.width
                visible: root.ready

                PersonRow {
                    name: root.members.owner.name ?? ""
                    detail: root.about(root.members.owner.isUser === true, [qsTr("Owner")])
                }
                Repeater {
                    // By number, so that a row keeps the focus when what it shows changes.
                    model: root.members.members.length

                    PersonRow {
                        id: member
                        required property int index
                        readonly property var entry: root.members.members[member.index]
                        readonly property string role: root.roles.find(role => role.value === member.entry?.canAdd)?.label ?? ""
                        name: member.entry?.name ?? ""
                        detail: root.about(member.entry?.isUser === true,
                                           [root.own && !root.smart ? "" : member.role,
                                            member.entry?.count > 0 ? qsTr("Added %Ln item(s)", "", member.entry.count) : ""])

                        AppComboBox {
                            objectName: "role"
                            anchors.verticalCenter: parent.verticalCenter
                            width: 236
                            visible: root.own && !root.smart
                            enabled: !root.members.busy
                            model: root.roles
                            textRole: "label"
                            valueRole: "value"
                            currentIndex: member.entry?.canAdd === true ? 1 : 0
                            Accessible.name: qsTr("What %1 can do").arg(member.name)
                            onActivated: {
                                root.failure = ""
                                if (currentValue !== member.entry.canAdd)
                                    root.members.setRole(member.entry.id, currentValue)
                            }
                        }
                        IconButton {
                            anchors.verticalCenter: parent.verticalCenter
                            visible: root.own
                            enabled: !root.members.busy
                            iconName: "close"
                            tip: qsTr("Stop sharing with %1").arg(member.name)
                            onClicked: root.unshareRequested(member.entry)
                        }
                    }
                }
            }
            Paragraph {
                visible: root.empty
                text: qsTr("Nobody else sees this album.")
            }
            MainButton {
                id: firstShare
                visible: root.empty && root.members.shareable
                enabled: !root.members.busy
                text: qsTr("Share with somebody…")
                onClicked: root.shareRequested()
            }
            Column {
                width: parent.width
                visible: root.ready && root.own
                spacing: 4

                AppSwitch {
                    id: downloads
                    objectName: "downloads"
                    text: qsTr("Allow downloads")
                    enabled: !root.members.busy
                    checked: root.members.allowsDownloads
                    onToggled: {
                        root.failure = ""
                        root.members.allowDownloads(checked)
                    }
                }
                Paragraph {
                    text: root.smart
                          ? qsTr("Members can download originals of everything the album shows. Downloaded files keep all their metadata, including where they were taken.")
                          : qsTr("Members can download originals. Downloaded files keep all their metadata, including where they were taken. This covers what you added and what others add while it is on.")
                    font.pixelSize: 13
                }
            }
            Paragraph {
                visible: root.ready && !root.own
                text: root.members.allowsDownloads
                      ? qsTr("Members can download originals, with all their metadata such as where they were taken. This covers what the owner added and what others add while it is on.")
                      : qsTr("Members can’t download originals. If the owner allows it later, that doesn’t cover what others added until then.")
            }
            Paragraph {
                // What keeps the list from showing says enough.
                visible: root.ready && text !== ""
                text: root.failure
                color: Theme.danger
            }
        }
    }
}
