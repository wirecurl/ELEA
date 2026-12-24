import QtQuick
import QtQuick.Controls.Basic
import Elea

// Chooses whom to share an album with, of those who do not see it yet, and what they may do.
AppDialog {
    id: root

    required property AlbumMembers members
    // Nobody can add to an album that fills itself.
    property bool smart: false

    signal chosen(string id, string name, bool canAdd)

    title: qsTr("Share with somebody")
    acceptText: qsTr("Share")
    acceptable: people.chosen !== ""
    onAboutToShow: {
        people.chosen = ""
        viewer.checked = true
        members.loadCandidates()
    }
    onAccepted: root.chosen(people.chosen, members.candidates.find(person => person.value === people.chosen).label,
                            contributor.checked)

    contentItem: Column {
        spacing: 14

        AppBusyIndicator {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: running
            running: root.members.candidatesStatus === AlbumMembers.Status.Asking
        }
        Label {
            width: 380
            visible: text !== ""
            text: {
                if (root.members.candidatesStatus === AlbumMembers.Status.Failed)
                    return Library.describeLive(root.members.candidatesProblem)
                return root.members.candidatesStatus === AlbumMembers.Status.Ready && people.count === 0
                        ? qsTr("The album is shared with everybody on this server.") : ""
            }
            wrapMode: Text.Wrap
            color: Theme.text
            font.pixelSize: 14
        }
        UserList {
            id: people
            people: root.members.candidates
        }
        Column {
            visible: people.count > 0 && !root.smart
            spacing: 6

            Label {
                text: qsTr("What they can do")
                color: Theme.text
                font.pixelSize: 14
                font.weight: Font.DemiBold
            }
            AppRadioButton {
                id: viewer
                text: qsTr("Can look")
            }
            AppRadioButton {
                id: contributor
                text: qsTr("Can look and add")
            }
        }
    }
}
