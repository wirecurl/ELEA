import QtQuick
import QtQuick.Controls.Basic
import Elea

// Chooses whom to invite into the shared library.
AppDialog {
    id: root

    required property Household household
    title: qsTr("Invite someone")
    acceptText: qsTr("Invite")
    acceptable: people.chosen !== ""
    onAboutToShow: {
        people.chosen = ""
        household.loadPeople()
    }
    onAccepted: household.invite(people.chosen, household.people.find(person => person.value === people.chosen).label)

    contentItem: Column {
        spacing: 14

        Label {
            width: 380
            text: qsTr("They join once they accept the invitation.")
            wrapMode: Text.Wrap
            color: Theme.secondaryText
            font.pixelSize: 14
        }

        AppBusyIndicator {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: running
            running: root.household.peopleLoading === Household.Loading.Running
        }

        Label {
            width: 380
            visible: text !== ""
            text: {
                if (root.household.peopleLoading === Household.Loading.Failed)
                    return Library.describeLive(root.household.peopleProblem)
                return root.household.peopleLoading === Household.Loading.Done && people.count === 0
                        ? qsTr("Everyone on this server is a member or invited.") : ""
            }
            wrapMode: Text.Wrap
            color: Theme.text
            font.pixelSize: 14
        }

        UserList {
            id: people
            people: root.household.people
        }
    }
}
