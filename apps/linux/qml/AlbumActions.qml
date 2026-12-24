import QtQuick
import Elea

// What can be done with a whole album, with the dialogs that ask first. An album is a map as in Library.albums.
Item {
    id: root

    signal told(string text)
    // The user is no longer in the album with this id.
    signal gone(string id)

    function askSharing(album: var) {
        sharing.album = album.id
        sharing.load()
        membersDialog.album = album
        membersDialog.open()
    }

    function askLeave(album: var) {
        leaveDialog.album = album
        leaveDialog.open()
    }

    AlbumMembers {
        id: sharing
        library: Library
        onDone: change => {
            if (change !== AlbumMembers.Change.Leave)
                return
            root.told(qsTr("You left “%1”.").arg(leaveDialog.album.name))
            root.gone(leaveDialog.album.id)
        }
        onFailed: (problem, details) => {
            const text = Library.describeLive(problem) + (problem === Library.Problem.Other ? "\n" + details : "")
            if (membersDialog.visible)
                membersDialog.failure = text
            else
                root.told(text)
        }
    }

    AlbumMembersDialog {
        id: membersDialog
        members: sharing
        onShareRequested: shareDialog.open()
        onUnshareRequested: member => {
            unshareDialog.member = member
            unshareDialog.open()
        }
    }

    ShareAlbumDialog {
        id: shareDialog
        members: sharing
        smart: membersDialog.smart
        onChosen: (id, name, canAdd) => {
            membersDialog.failure = ""
            if (!membersDialog.smart) {
                sharing.share(id, canAdd, false)
                return
            }
            futureDialog.person = id
            futureDialog.name = name
            futureDialog.open()
        }
    }

    ConfirmDialog {
        id: futureDialog
        property string person
        property string name
        title: qsTr("Share photos you haven’t seen yet?")
        text: qsTr("%1 sees what the album shows now, and every photo that matches later, without anybody asking you. People and places are recognised automatically, and that can go wrong.").arg(futureDialog.name)
        acceptText: qsTr("Share")
        onAccepted: sharing.share(futureDialog.person, false, true)
    }

    ConfirmDialog {
        id: unshareDialog
        property var member: null
        title: qsTr("Stop sharing with %1?").arg(unshareDialog.member?.name ?? "")
        text: {
            const parts = [qsTr("%1 no longer sees the album.").arg(unshareDialog.member?.name ?? "")]
            if (unshareDialog.member?.count > 0)
                parts.push(qsTr("%Ln item(s) they added leave it too and stay in their library.", "", unshareDialog.member.count))
            return parts.join(" ")
        }
        acceptText: qsTr("Stop sharing")
        destructive: true
        onAccepted: {
            membersDialog.failure = ""
            sharing.unshare(unshareDialog.member.id)
        }
    }

    ConfirmDialog {
        id: leaveDialog
        property var album: null
        title: qsTr("Leave “%1”?").arg(leaveDialog.album?.name ?? "")
        text: qsTr("You no longer see it, and what you added leaves it. Your photos and videos stay in your library.")
        acceptText: qsTr("Leave")
        destructive: true
        onAccepted: {
            sharing.album = leaveDialog.album.id
            sharing.leave()
        }
    }
}
