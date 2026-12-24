import QtQuick
import QtQuick.Controls.Basic
import Elea

// Makes a smart album, or changes the criteria of one, beside what they match. Stays open until the server has it.
AppDialog {
    id: root

    // As in Library.albums; null for a new one.
    property var album: null
    // Why the album was not saved; empty while nothing went wrong.
    property string failure
    readonly property bool ready: draft.status === SmartAlbumForm.Status.Ready

    signal created(string id, string name)

    function askNew() {
        root.start(null)
    }

    function askCriteria(album: var) {
        root.start(album)
    }

    function start(album: var) {
        root.album = album
        root.failure = ""
        name.clear()
        fields.showsMore = false
        draft.load(album?.id ?? "")
        root.open()
    }

    function describe(problem: int, details: string): string {
        if (problem === Library.Problem.AlbumNotShareable)
            return qsTr("An album that others see can’t leave people or places out.")
        return Library.describeLive(problem) + (problem === Library.Problem.Other ? "\n" + details : "")
    }

    title: root.album === null ? qsTr("New smart album") : qsTr("Criteria of “%1”").arg(root.album.name)
    acceptText: root.album === null ? qsTr("Create") : qsTr("Save")
    acceptable: draft.complete && !draft.busy && (root.album !== null || name.text.trim() !== "")
    waits: true
    busy: draft.busy
    // Only then is there a field.
    onReadyChanged: if (root.ready && root.album === null) name.forceActiveFocus()
    onApplied: {
        root.failure = ""
        draft.save(name.text.trim(), false)
    }

    SmartAlbumForm {
        id: draft
        library: Library
        onSaved: id => {
            root.close()
            if (root.album === null)
                root.created(id, name.text.trim())
        }
        onAcceptanceNeeded: futureDialog.open()
        onFailed: (problem, details) => root.failure = root.describe(problem, details)
    }

    ConfirmDialog {
        id: futureDialog
        title: qsTr("Share photos you haven’t seen yet?")
        text: qsTr("Others see this album. They will see what the new criteria match, now and later, without anybody asking you. People and places are recognised automatically, and that can go wrong.")
        acceptText: qsTr("Save")
        onAccepted: draft.save("", true)
    }

    component Paragraph: Label {
        width: parent ? parent.width : 0
        visible: text !== ""
        wrapMode: Text.Wrap
        color: Theme.secondaryText
        font.pixelSize: 14
    }

    contentItem: Column {
        id: content
        // What the title, the buttons and the edges of the window take is left out.
        readonly property real room: (root.parent?.height ?? 0) - 260
        spacing: 16

        Paragraph {
            width: Math.min(760, (root.parent?.width ?? 0) - 100)
            text: draft.status === SmartAlbumForm.Status.Failed ? "" : root.album === null
                  ? qsTr("It fills itself with everything in your library that meets all criteria, now and later.")
                  : qsTr("The album shows what meets all of them.")
        }
        AppBusyIndicator {
            anchors.horizontalCenter: parent.horizontalCenter
            running: draft.status === SmartAlbumForm.Status.Asking
            visible: running
        }
        Paragraph {
            visible: draft.status === SmartAlbumForm.Status.Failed
            text: Library.describeLive(draft.problem)
            color: Theme.text
        }
        IconButton {
            visible: draft.status === SmartAlbumForm.Status.Failed
            text: qsTr("Try Again")
            fill: Theme.control
            onClicked: draft.load(draft.album)
        }
        NoteCard {
            width: parent.width
            visible: draft.status === SmartAlbumForm.Status.Newer
            title: qsTr("Made with a newer version")
            text: qsTr("This version of the app can’t show or change the criteria of this album. Update the app or change them in the browser.")
        }
        Row {
            id: columns
            width: parent.width
            visible: root.ready
            spacing: 28

            ControlsPage {
                id: scroll
                width: columns.width - matches.width - columns.spacing
                height: Math.min(contentHeight, content.room)

                Column {
                    // Beside the scroll bar.
                    width: scroll.width - 12
                    spacing: 18

                    NoteCard {
                        width: parent.width
                        visible: draft.lacksSomething
                        title: qsTr("A criterion no longer applies")
                        text: qsTr("A person, place or album no longer exists or is no longer yours to see. It is already taken out below. Check what the album shows before you save.")
                    }
                    NoteCard {
                        width: parent.width
                        visible: draft.hasUnknown
                        title: qsTr("There are more criteria")
                        text: qsTr("This version of the app doesn’t know all criteria of this album. Those it doesn’t know stay as they are.")
                    }
                    AppTextField {
                        id: name
                        objectName: "smartName"
                        width: parent.width
                        visible: root.album === null
                        // As long as the server takes.
                        maximumLength: 100
                        placeholderText: qsTr("Name")
                        Accessible.name: qsTr("Name")
                    }
                    CriteriaFields {
                        id: fields
                        width: parent.width
                        form: draft
                    }
                }
            }
            CriteriaMatches {
                id: matches
                width: 240
                form: draft
            }
        }
        Paragraph {
            text: root.failure
            color: Theme.danger
            Accessible.role: Accessible.AlertMessage
        }
    }
}
