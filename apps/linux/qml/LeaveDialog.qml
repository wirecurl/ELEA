import QtQuick
import QtQuick.Controls.Basic
import Elea

// Asks what to keep before the user leaves the shared library; its last member takes everything and has no choice.
AppDialog {
    id: root

    required property Household household
    readonly property bool last: household.members.length < 2

    component Choice: RadioButton {
        id: choice
        property string description
        width: 420
        leftPadding: 0

        contentItem: Column {
            leftPadding: choice.indicator.width + choice.spacing
            spacing: 2

            Label {
                text: choice.text
                color: Theme.text
                font.pixelSize: 14
                font.weight: Font.Medium
            }
            Label {
                width: choice.availableWidth - parent.leftPadding
                text: choice.description
                wrapMode: Text.Wrap
                color: Theme.secondaryText
                font.pixelSize: 13
            }
        }
    }

    title: last ? qsTr("Dissolve %1?").arg(household.name) : qsTr("Leave %1?").arg(household.name)
    acceptText: last ? qsTr("Dissolve") : qsTr("Leave")
    destructive: true
    onAboutToShow: everything.checked = true
    onAccepted: household.leave(everything.checked)

    contentItem: Column {
        spacing: 16

        Label {
            width: 420
            text: root.last
                  ? qsTr("You are its last member. Everything in it, the trash included, moves into your personal library, and the shared library is gone.")
                  : qsTr("Everything in it stays for the other members, and your rules for sharing automatically end. Your personal library keeps copies of what you choose; they share the stored files, so they take hardly any space. Nothing in the trash is copied.")
            wrapMode: Text.Wrap
            color: Theme.secondaryText
            font.pixelSize: 14
        }

        Column {
            visible: !root.last
            spacing: 10

            Label {
                text: qsTr("Keep a copy of")
                color: Theme.text
                font.pixelSize: 14
                font.weight: Font.DemiBold
            }
            Choice {
                id: everything
                text: qsTr("Everything")
                description: qsTr("Every photo and video in the shared library, whoever added it.")
            }
            Choice {
                text: qsTr("Only what I added")
                description: qsTr("The photos and videos you brought into the shared library.")
            }
        }
    }
}
