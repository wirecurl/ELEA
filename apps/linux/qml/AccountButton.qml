import QtQuick
import QtQuick.Controls.Basic
import Elea

// The avatar of the signed-in user; opens the account menu. A badge tells of open invitations into the shared library.
ToolButton {
    id: root

    required property Household household
    readonly property int invitations: household.member ? 0 : household.received.length

    signal householdRequested

    implicitWidth: 44
    implicitHeight: 44
    // The ring and the gap between it and the picture.
    padding: 4
    hoverEnabled: true
    Accessible.name: invitations > 0 ? qsTr("Account, %Ln invitation(s)", "", invitations) : qsTr("Account")
    ToolTip.text: Library.userName
    ToolTip.visible: hovered && !menu.visible
    ToolTip.delay: 700
    onClicked: menu.open()

    background: Rectangle {
        radius: width / 2
        color: "transparent"
        border.width: root.visualFocus ? 2 : 1.5
        border.color: root.visualFocus ? Theme.accent : root.hovered ? Qt.rgba(1, 1, 1, 0.5) : Qt.rgba(1, 1, 1, 0.24)
        Behavior on border.color { ColorAnimation { duration: Theme.fast } }
    }

    contentItem: Avatar {
        opacity: root.pressed ? 0.8 : 1
    }

    Rectangle {
        objectName: "invitationBadge"
        x: root.width - width + 2
        y: -2
        visible: root.invitations > 0
        width: 18
        height: 18
        radius: height / 2
        color: Theme.accent

        Label {
            anchors.centerIn: parent
            text: Qt.locale().toString(root.invitations)
            color: Theme.text
            font.pixelSize: 11
            font.weight: Font.Bold
        }
    }

    AppMenu {
        id: menu
        y: root.height + 10
        x: root.width - width
        width: Math.max(implicitWidth, trashNotices.implicitWidth + leftPadding + rightPadding)

        // Who is signed in; not a choice.
        Row {
            width: parent ? parent.width : 0
            leftPadding: 12
            rightPadding: 12
            topPadding: 8
            bottomPadding: 10
            spacing: 12

            Avatar {
                width: 42
                height: 42
                anchors.verticalCenter: parent.verticalCenter
            }

            Column {
                width: parent.width - 24 - 42 - parent.spacing
                spacing: 2

                Label {
                    width: parent.width
                    text: Library.userName
                    elide: Text.ElideRight
                    color: Theme.text
                    font.pixelSize: 15
                    font.weight: Font.Bold
                }
                Label {
                    width: parent.width
                    text: Library.login
                    elide: Text.ElideRight
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }
                Label {
                    visible: Library.readOnly
                    topPadding: 6
                    text: qsTr("Read-only")
                    color: Theme.tertiaryText
                    font.pixelSize: 12
                    font.weight: Font.DemiBold
                }
                Label {
                    width: parent.width
                    visible: Library.pendingChanges > 0
                    topPadding: 6
                    wrapMode: Text.Wrap
                    text: Library.queueProblem === Library.Problem.None
                          ? qsTr("Saving %Ln change(s)…", "", Library.pendingChanges)
                          : qsTr("%Ln change(s) waiting to be saved", "", Library.pendingChanges)
                    color: Library.queueProblem === Library.Problem.None ? Theme.secondaryText : Theme.danger
                    font.pixelSize: 12
                    font.weight: Font.DemiBold
                }
            }
        }

        MenuSeparator {
            topPadding: 4
            bottomPadding: 4
            contentItem: Rectangle {
                implicitHeight: 1
                color: Theme.hairline
            }
        }

        AppMenuItem {
            visible: Library.backend === Library.Backend.Elea
            text: qsTr("Shared Library…")
            hint: root.invitations > 0 ? qsTr("Invitation") : ""
            onTriggered: root.householdRequested()
        }
        // A switch inside a menu takes no keyboard focus there, so the setting is a checkable row.
        AppMenuItem {
            id: trashNotices
            visible: Library.backend === Library.Backend.Elea
            text: qsTr("Trash notifications")
            checkable: true
            checked: Library.trashNotices
            enabled: Library.noticeSettingsKnown && !Library.savingNotices && !Library.expired
            onTriggered: {
                Library.setTrashNotices(checked)
                // Toggling replaced the binding; the row shows the setting as the server keeps it.
                checked = Qt.binding(() => Library.trashNotices)
            }
        }
        AppMenuSeparator {
            visible: Library.backend === Library.Backend.Elea
        }

        AppMenuItem {
            text: qsTr("Sync now")
            enabled: !Library.refreshing
            onTriggered: Library.refresh()
        }
        AppMenuItem {
            text: qsTr("Sign out…")
            enabled: !Library.signingOut
            onTriggered: signOut.open()
        }
    }

    SignOutDialog {
        id: signOut
    }
}
