pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// Chooses whom to invite into the shared library.
AppDialog {
    id: root

    required property Household household
    // The id of who is chosen.
    property string chosen

    title: qsTr("Invite someone")
    acceptText: qsTr("Invite")
    acceptable: chosen !== ""
    onAboutToShow: {
        chosen = ""
        household.loadPeople()
    }
    onAccepted: household.invite(chosen, household.people.find(person => person.value === chosen).label)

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

        ListView {
            id: people
            width: 380
            height: Math.min(contentHeight, 264)
            visible: count > 0
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            model: root.household.people
            ScrollBar.vertical: ScrollBar {}

            delegate: RadioDelegate {
                id: person
                required property var modelData
                width: people.width
                text: person.modelData.label
                checked: person.modelData.value === root.chosen
                onClicked: root.chosen = person.modelData.value

                indicator: RadioMark {
                    x: person.width - width - person.rightPadding
                    y: (person.height - height) / 2
                    button: person
                }
                contentItem: Row {
                    spacing: 12

                    Initials {
                        width: 32
                        height: 32
                        name: person.text
                        color: Theme.accent
                    }
                    Label {
                        anchors.verticalCenter: parent.verticalCenter
                        width: person.availableWidth - person.indicator.width - 32 - 2 * parent.spacing
                        text: person.text
                        elide: Text.ElideRight
                        color: Theme.text
                        font.pixelSize: 14
                        font.weight: Font.Medium
                    }
                }
                background: Rectangle {
                    radius: 10
                    color: person.hovered || person.visualFocus ? Theme.controlHover : "transparent"
                }
            }
        }
    }
}
