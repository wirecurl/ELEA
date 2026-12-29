pragma ComponentBehavior: Bound
import QtQuick
import Elea

// The links that show an album of the user's to people without an account: lists, makes and revokes them. What changes
// here holds at once.
AppDialog {
    id: root

    // As in Library.albums.
    property var album: null
    readonly property bool smart: root.album?.smart === true
    readonly property bool ready: shared.status === AlbumLinks.Status.Ready
    readonly property bool empty: root.ready && shared.links.length === 0
    // Why the last link was not revoked; empty for none.
    property string failure

    function ask(album: var) {
        root.album = album
        root.failure = ""
        shared.album = album.id
        shared.load()
        root.open()
    }

    function describe(problem: int, details: string): string {
        // One made while the server was away waits for it.
        if (problem === Library.Problem.AlbumGone)
            return qsTr("The server doesn’t have this album yet, or no longer has it.")
        return Library.describeLive(problem) + (problem === Library.Problem.Other && details !== "" ? "\n" + details : "")
    }

    title: qsTr("Links to “%1”").arg(root.album?.name ?? "")
    acceptText: qsTr("Done")
    cancellable: false
    // Nobody should leave in the belief that a link is revoked.
    acceptable: !shared.busy
    busy: shared.busy
    leads: !firstLink.visible
    tools: IconButton {
        visible: root.ready && shared.shareable && !root.empty
        enabled: !shared.busy
        iconName: "plus"
        tip: qsTr("New link…")
        onClicked: newDialog.open()
    }

    AlbumLinks {
        id: shared
        library: Library
        onCreated: {
            newDialog.close()
            addressDialog.open()
        }
        onFailed: (problem, details) => {
            if (newDialog.visible)
                newDialog.failure = root.describe(problem, details)
            else
                root.failure = root.describe(problem, details)
        }
    }

    NewLinkDialog {
        id: newDialog
        links: shared
        smart: root.smart
    }

    LinkAddressDialog {
        id: addressDialog
        links: shared
    }

    ConfirmDialog {
        id: revokeDialog
        property string link
        title: qsTr("Revoke this link?")
        text: qsTr("It stops working at once, also for people who opened it before. This can’t be undone.")
        acceptText: qsTr("Revoke")
        destructive: true
        onAccepted: {
            root.failure = ""
            shared.revoke(revokeDialog.link)
        }
    }

    component LinkRow: Item {
        id: row
        // As in AlbumLinks.links.
        required property var link
        readonly property string name: row.link.label !== "" ? row.link.label : qsTr("Link from %1").arg(row.link.created)

        width: parent ? parent.width : 0
        height: Math.max(56, texts.implicitHeight + 16)

        Image {
            id: icon
            anchors.verticalCenter: parent.verticalCenter
            width: 22
            height: 22
            source: Theme.icon("link")
            sourceSize: Qt.size(width, height)
            opacity: row.link.expired ? 0.4 : 1
        }
        Column {
            id: texts
            anchors.left: icon.right
            anchors.leftMargin: 14
            anchors.right: revoke.left
            anchors.rightMargin: 14
            anchors.verticalCenter: parent.verticalCenter
            spacing: 2

            AppLabel {
                width: parent.width
                text: row.name
                wrapMode: Text.Wrap
                maximumLineCount: 2
                elide: Text.ElideRight
                color: Theme.text
                font.pixelSize: 15
                font.weight: Font.Medium
            }
            AppLabel {
                width: parent.width
                text: {
                    const link = row.link
                    const parts = [qsTr("Created %1").arg(link.created),
                                   link.expires === "" ? qsTr("Never expires")
                                   : (link.expired ? qsTr("Expired %1") : qsTr("Expires %1")).arg(link.expires)]
                    if (link.password)
                        parts.push(qsTr("Password"))
                    if (link.access === AlbumLinks.Access.Add)
                        parts.push(qsTr("Only for adding"))
                    else if (link.access === AlbumLinks.Access.ViewAndAdd)
                        parts.push(qsTr("Guests can add"))
                    if (link.downloads && link.access !== AlbumLinks.Access.Add)
                        parts.push(link.originals ? qsTr("Originals with place") : qsTr("Downloads"))
                    return parts.join("  ·  ")
                }
                wrapMode: Text.Wrap
                color: Theme.secondaryText
                font.pixelSize: 13
            }
        }
        IconButton {
            id: revoke
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            enabled: !shared.busy
            text: qsTr("Revoke…")
            fill: Theme.control
            Accessible.name: qsTr("Revoke %1").arg(row.name)
            onClicked: {
                revokeDialog.link = row.link.id
                revokeDialog.open()
            }
        }
    }

    contentItem: DialogScroll {
        id: scroll
        implicitWidth: 560
        room: root.parent.height

        Column {
            x: scroll.slack
            width: scroll.width
            spacing: 16

            Paragraph {
                text: qsTr("People with a link see this album without an account: its photos and videos and when they were taken, as the album changes. Nothing else from your library.")
            }
            Paragraph {
                visible: !root.smart && root.album?.members > 0
                text: qsTr("What others added to this shared album doesn’t show through a link, unless it is in your library too.")
            }
            SmartSharingNote {
                width: parent.width
                visible: root.smart
                blocked: root.ready && !shared.shareable
            }
            AppBusyIndicator {
                anchors.horizontalCenter: parent.horizontalCenter
                running: shared.status === AlbumLinks.Status.Asking
                visible: running
            }
            Paragraph {
                visible: shared.status === AlbumLinks.Status.Failed
                text: root.describe(shared.problem, "")
                color: Theme.text
            }
            IconButton {
                visible: shared.status === AlbumLinks.Status.Failed
                text: qsTr("Try Again")
                fill: Theme.control
                onClicked: {
                    root.failure = ""
                    shared.load()
                }
            }
            Column {
                width: parent.width
                visible: root.ready && !root.empty

                Repeater {
                    model: shared.links

                    LinkRow {
                        required property var modelData
                        link: modelData
                    }
                }
            }
            Paragraph {
                visible: root.empty
                text: qsTr("No links yet.")
                color: Theme.text
            }
            MainButton {
                id: firstLink
                visible: root.empty && shared.shareable
                enabled: !shared.busy
                text: qsTr("New link…")
                onClicked: newDialog.open()
            }
            Paragraph {
                visible: root.ready && (!root.smart || !root.empty)
                text: root.smart ? qsTr("To change a link, open the album in the browser.")
                                 : qsTr("To change a link or let guests add photos through one, open the album in the browser.")
                font.pixelSize: 13
            }
            Paragraph {
                // What keeps the list from showing says enough.
                visible: root.ready && text !== ""
                text: root.failure
                color: Theme.danger
                Accessible.role: Accessible.AlertMessage
            }
        }
    }
}
